# Cascade Automation

Cascade runs declarative workflows ("flows") over the same runtime the CLI and desktop use. A flow is a YAML file in `<workspace>/.cascade/flows/<name>.yaml` describing a directed acyclic graph of nodes.

## Commands

```text
cascade flow list
cascade flow validate [name]
cascade flow show <name>
cascade flow run <name> [--input "text"] [--dry-run]
cascade flow runs [--limit 10]
cascade flow delete <name>
cascade flow tick
```

`--dry-run` prints the execution order with the authorization decision for each node and runs nothing. `cascade flow tick` runs the scheduled flows whose interval has elapsed; Cascade does not keep a background daemon, so call it from the operating system scheduler.

## Flow file

```yaml
name: daily-brief
description: what this flow does
trigger:
  kind: schedule        # manual (default) or schedule
  every_minutes: 1440
nodes:
  - id: feed
    kind: http.request
    with: { url: https://example.com/items.json }
  - id: summary
    kind: llm.ask
    needs: [feed]
    with: { prompt: "Summarize:\n{{ feed.body }}" }
```

Node ids and flow names are lowercase ASCII with `-` or `_`. `needs` defines the edges; a cycle, an unknown dependency, a duplicate id or an unknown node kind is rejected at load time, so a broken flow never starts.

`position` is an optional `{ x, y }` pair the visual editor writes so the canvas layout survives a reload. It has no effect on execution, and a flow written by hand without it still lays out automatically.

## Visual editor

The desktop app has an Automations page that edits the same YAML files. It lists the flows in the workspace, draws the graph on a canvas, and keeps the file as the single source of truth: there is no separate editor database.

- Drag a node by its header to move it; the position is saved with the flow.
- Drag from a node's right-hand port onto another node to add a dependency.
- The inspector edits the node name, its arguments, which nodes it runs after, and which branch of a condition it belongs to. Renaming a node rewrites every reference to it.
- **Check** runs the same authorization pass as `--dry-run` and marks the nodes the active policy would block, before anything executes.
- **Run** executes the flow through `flow::exec::run`, then shows each node's duration and output, including the nodes a condition skipped.
- The executions list is the same `runs.json` history the CLI prints.

Nothing about the editor widens what a flow may do. It calls the same `flow::save`, `flow::exec::run` and authorization code as the CLI, so a node the policy refuses in the terminal is refused on the canvas.

## Branching

A `logic.if` node compares two rendered values and publishes `matched` as `true` or `false`. A node that depends on it may declare which side it belongs to:

```yaml
  - id: gate
    kind: logic.if
    needs: [feed]
    with: { left: "{{ feed.body }}", operator: not-empty }
  - id: publish
    kind: file.write
    needs: [gate]
    branch: true
    with: { path: brief.md, content: "{{ gate.value }}" }
```

Operators: `equals`, `not-equals`, `contains`, `starts-with`, `empty`, `not-empty`, `greater-than`, `less-than`. The ordering operators compare numerically when both sides parse as numbers and lexically otherwise.

A node on the branch that was not taken is skipped, and skipping propagates to everything that depends on it, so only one side of a condition performs side effects. A skipped node is recorded in the run with `skipped: true` rather than being silently dropped. `branch` on a node that depends on no `logic.if` node is rejected at load time.

## Node kinds and required capability

| Kind | Purpose | Capability | Outputs |
| --- | --- | --- | --- |
| `http.request` | GET, or POST with a JSON body | network policy | `body` |
| `llm.ask` | Ask the configured provider | provider call | `text` |
| `file.read` | Read a workspace file | workspace read | `text` |
| `file.write` | Write a workspace file | workspace write | `path`, `bytes` |
| `shell.run` | Run a command in the sandbox | process sandbox | `stdout`, `stderr`, `code` |
| `text.template` | Render text from other outputs | workspace read | `text` |
| `json.extract` | Read a JSON pointer | workspace read | `text` |
| `logic.if` | Compare two values and pick a branch | workspace read | `matched`, `value` |
| `data.set` | Publish named fields from templates | workspace read | one per field |

## Templating

`{{ node.field }}` substitutes a previous node's output; `{{ input.text }}`, `{{ flow.name }}`, `{{ now.iso }}` and `{{ now.date }}` are built in. Placeholders are plain key lookups: there are no filters, expressions or function calls, so a flow file cannot execute code through a template. An unknown key fails the run instead of rendering empty.

`data.set` treats every key in `with` as a field name, so `{{ fields.title }}` reads the field named `title` from a node called `fields`. Field names follow the same lowercase ASCII rule as node ids.

`data.set` treats every key in `with` as a field name, so `{{ fields.title }}` reads the field named `title` from a node called `fields`. Field names follow the same lowercase ASCII rule as node ids.

## Security

Every node is authorized before the flow starts, so a flow that would be blocked halfway never performs its earlier side effects:

- `http.request` goes through `network::check_url`, so deny-by-default, allowlists, blocklists, the HTTPS requirement and the private-address rules all apply. Redirects are not followed. Credentials are referenced by environment variable name (`auth_env`) and sent as a bearer header; the value is never templated, logged or written into run history.
- `file.read` and `file.write` resolve through the workspace boundary, so `../` escapes are refused. Writes require `auto-accept-edits` or `bypass`; `plan` and `manual` are read-only.
- `shell.run` requires `bypass` and a working sandbox backend. Where no backend can guarantee isolation, including Windows today, the node is refused rather than run unsandboxed.
- `llm.ask` requires an enabled provider and goes through the same provider path as chat, including its network checks.

## Limits

At most 64 nodes per flow; each node output is truncated at 1 MiB; a run is bounded to 900 seconds; flow files are capped at 256 KiB; the last 200 runs are kept in `.cascade/flows/runs.json`. Run history records node ids, kinds, durations, outputs and errors.

## Remote servers

Cascade can work on servers over SSH, like an IDE's remote development (`src/remote.rs`). Add a server with `/remote` in the desktop app or `cascade remote scan <address>` and `cascade remote add <name> --address ... --user ... --fingerprint SHA256:...`: Cascade shows the server's host key fingerprints, you pin the one the server's owner confirms, and every later connection checks that key strictly against Cascade's own known_hosts file. Connections use the system's OpenSSH client with keys only (batch mode, no password prompts), never forward the SSH agent, X11 or ports, and obey the network policy and firewall. Server definitions are sealed in the vault.

- **Agent.** In Code and Cowork the assistant gets `remote_run` (a program and its arguments, quoted for the remote shell so nothing is interpreted) and `remote_write` (writes a file through `dd`, no shell redirection). It asks first, except in Bypass mode, or in accept-edits mode on servers marked for automation; Plan mode never runs them.
- **Routines.** A `remote.run` step (`host`, `argv`, optional `seconds`) runs on servers marked for automation and fails the routine when the command fails, with `stdout`, `stderr` and `code` for later steps.
- **Terminal.** `/remote` lists servers and opens a small terminal for each.
