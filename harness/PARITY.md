# Parity: `cascade` CLI vs TUI

Goal: the TUI (`cascade` with no args, `src/ui/mod.rs`) and the CLI (`src/main.rs` subcommands) expose the same features. Only the interface may differ.

## How the two stay equal

A TUI slash command `/<group> …` runs `cascade <group> …` in the background and puts the output in the chat (`src/ui/jobs.rs`). One implementation, so the two cannot drift.

| Kind | Commands in the TUI |
|---|---|
| Run once | `/status /doctor /model /session /vault /index /remote /sandbox /engine /api /skill /flow /vision /image /audio /graph /brain /profile /photos3d /train /agent /run /herd` |
| Serve until stopped | `/serve /fleet /chat-api /devtools`, listed by `/jobs`, ended by `/stop <n>` |
| Terminal only | `cascade start`, `cascade acp` (they take over stdin and stdout) |

`/model` and `/api` without words open the TUI dialogs.

## Features with their own TUI form

| Feature | CLI | TUI |
|---|---|---|
| Chat | `chat -q` (`--json`, `--yes`) | chat box |
| Resume a chat | `chat --resume`, `chat -c` | `/sessions`, `/history` |
| New, rename, export, clear a chat | `session new`, `rename`, `export`, `clear` | `/new`, `/rename`, `/export`, `/clear` |
| Rewind and redo | `session rewind`, `session redo` | `/session rewind`, `/session redo` |
| Mode | `chat --mode <m>` | `/mode`, `/chat` … `/ultra` |
| Plan and build | `permissions plan`, `permissions manual` | `/plan`, `/build`, Tab |
| Permissions | `permissions [value]` | `/permissions` |
| Network | `network` | `/network`, settings dialog |
| Tools | `tools` | `/tools` |
| Plugins and skills | `extensions`, `skill` | `/plugins`, `/extensions`, `/skills` |
| Settings | `config` (show) | `/settings` |
| Theme | `theme [dark\|light]` | `/theme`, Ctrl-P |
| Help | `--help` | `/help` |

## Remaining differences

- Bypass permissions can only be confirmed in the TUI settings.
- Effort and thinking are changed in the TUI settings; the CLI has no command for them.
- `/compact` is TUI only: `chat -q` runs one turn and keeps no context window between runs.
- Bridged commands get no stdin, so one that asks a question gets end of input.
