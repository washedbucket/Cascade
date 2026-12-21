# Cascade browser

The safety layer of the browser in the Cascade desktop app, and a standalone filtering proxy built from it.

Every address the browser or one of Cascade's tools opens goes through `decide` first. It:

- upgrades plain HTTP to HTTPS;
- refuses private, loopback and reserved addresses, so a web page cannot reach devices on your network;
- applies Cascade's network policy to pages the assistant opens, and lets the assistant browse only when its AI
  browsing switch is on;
- blocks ads, trackers and dangerous sites with the same filter lists SE uses, and hides page elements with
  cosmetic rules;
- checks downloads: a safe file name, the real file type from its first bytes, and a warning for executables and
  scripts.

## The standalone proxy

`cascade-browser-proxy` puts the same checks in front of any browser on this computer:

```sh
cargo run --release -p cascade-browser --bin cascade-browser-proxy -- --listen 127.0.0.1:8118
```

Then set the browser's HTTP and HTTPS proxy to `127.0.0.1:8118`. HTTPS stays end to end: the proxy sees which site is
opened, never the page contents.

| Flag | Variable | Default | Meaning |
| --- | --- | --- | --- |
| `--listen` | `CASCADE_PROXY_LISTEN` | `127.0.0.1:8118` | Loopback address and port |
| `--data` | `CASCADE_PROXY_DATA` | `cascade-proxy-data` | Folder for the filter lists and settings |
| `--update-hours` | `CASCADE_PROXY_UPDATE_HOURS` | 24 | Hours between filter-list updates; 0 keeps the lists |

Only programs on this computer can connect; it does not listen on other addresses.

## For agents (MCP)

`cascade-browser-proxy --mcp` serves the checks to an agent as a Model Context Protocol server on standard input and
output, instead of the proxy. Its tool, `check_url` (`url`, optional `page`), says what the browser would do with an
address without opening it: allow, upgrade to HTTPS, or block with the reason.

```json
{ "mcpServers": { "cascade-browser": { "command": "cascade-browser-proxy", "args": ["--mcp"] } } }
```

## Inside Cascade

The desktop app runs the proxy for its own browser windows (`Gate::Browser`, which serves only Cascade's processes)
and for commands the assistant runs (`Gate::Commands`, which applies the network policy only). The harness installs
its feature switches with `cascade_browser::features::install`; on its own the browser blocks ads and trackers and
leaves AI browsing and developer tools off.

## Source map

| File | What it holds |
| --- | --- |
| `src/lib.rs` | `decide`, cosmetic rules, download checks |
| `src/proxy.rs` | The local HTTP proxy and its gates |
| `src/features.rs` | Feature switches from the host program |
| `src/main.rs` | The standalone `cascade-browser-proxy` |

## License

License: BSD 3-Clause, see [LICENSE.md](../LICENSE.md). No warranty.
