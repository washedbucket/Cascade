# SE

A private metasearch engine. SE asks several search engines at once, merges and ranks what they return, and strips
ads, trackers and dangerous sites before you see a result. It keeps no request logs, gives each visitor a short-lived
anonymous session instead of an account, and works with or without AI.

SE runs in two ways:

- **On its own**, as the `se` server or its Docker image, with no AI and nothing else from Cascade.
- **Inside Cascade**, where the desktop app opens it as Cascade Search and the assistant uses it as its web search
  tool. There it adds AI overviews and image search by description through the [host
  interface](#embedding-se).

## What it does

- Web, image, news, video, shopping and map results from DuckDuckGo, Brave, Bing, Wikipedia, Wikimedia Commons,
  Google News, SepiaSearch and OpenStreetMap (Nominatim and Photon).
- Ad, tracker and malware blocking with Cascade's own filter lists (EasyList-style rules) and live threat feeds.
- Ymy own blocked sites, safe search, a "skip the most popular sites" ranking (from the Tranco top-million list), and
  a theme, all kept in a compressed cookie rather than on the server.
- Instant answers: a calculator, unit and temperature conversion, base64, password generation, `!bangs` that jump to a
  site's own search.
- Maps with offline routing between points.
- Image tools: metadata detection and stripping, and lookups by file hash.
- Rate limiting per visitor with a cool-down for abusive clients, and an optional access token.

## Run it

### With Docker

From the repository root:

```sh
docker build -f se/Dockerfile -t se .
docker run -d --name se -p 127.0.0.1:8080:8080 -v se-data:/data se
```

Open http://localhost:8080. To reach it from other machines, publish the port on another address and set a token:

```sh
docker run -d --name se -p 8080:8080 -v se-data:/data -e SE_TOKEN=pick-a-long-secret se
```

Visitors then open `http://your-host:8080/?key=pick-a-long-secret` once; a cookie remembers them.

[`docker/compose.yaml`](docker/compose.yaml) is a ready Docker Compose file:

```sh
docker compose -f se/docker/compose.yaml up -d
```

Behind a reverse proxy that serves HTTPS, set `SE_SECURE_COOKIES=true`.

### Without Docker

```sh
cargo run --release -p se -- --listen 127.0.0.1:8080 --data ./se-data
```

### Settings

Every flag can also be set as an environment variable.

| Flag | Variable | Default | Meaning |
| --- | --- | --- | --- |
| `--listen` | `SE_LISTEN` | `127.0.0.1:8080` | Address and port to listen on (`0.0.0.0:8080` in the Docker image) |
| `--data` | `SE_DATA` | `se-data` | Folder for filter lists, the popularity ranking and the network policy (`/data` in the image) |
| `--token` | `SE_TOKEN` | none | Ask visitors for this token before serving them |
| `--secure-cookies` | `SE_SECURE_COOKIES` | off | Mark cookies Secure (for HTTPS) |
| `--requests-per-minute` | `SE_REQUESTS_PER_MINUTE` | 60 | Searches one visitor may run per minute |
| `--update-hours` | `SE_UPDATE_HOURS` | 24 | Hours between updates of the filter lists and the Tranco popularity ranking; 0 keeps them as they are |

SE only contacts the search engines and list sources above: its network policy is an allowlist written into the
data folder on first start.

## HTTP interface

| Method and path | What it returns |
| --- | --- |
| `GET /` | The start page |
| `GET /search?q=...&c=all` | Results as a page; `c` is `all`, `images`, `news`, `videos`, `shopping` or `maps` |
| `GET /api/search?q=...` | The same results as JSON |
| `GET /img?u=...` | An image through SE, so the image host does not see the visitor |
| `GET /settings`, `POST /settings`, `GET /api/settings` | The settings page, saving it, and the settings as JSON |
| `POST /history/clear` | Forgets this visitor's search history |
| `POST /session/close` | Ends this visitor's session |

Every response carries a strict content security policy, `no-referrer` and `nosniff`.

## For agents (MCP)

`se --mcp` serves search to an agent as a Model Context Protocol server on standard input and output, instead of
the site. It has one tool, `search` (`query`, optional `category`), and returns the same filtered results as text.

```json
{ "mcpServers": { "se": { "command": "se", "args": ["--mcp", "--data", "se-data"] } } }
```

## Embedding SE

SE is also a library. A program that embeds it can add AI by implementing `se::host::Host` and installing it
once at start:

```rust
use se::host::{Host, Reply};
use std::path::Path;

struct MyHost;

impl Host for MyHost {
    fn default_model(&self, _workspace: &Path) -> anyhow::Result<String> {
        Ok("my-model".into())
    }

    fn complete<'a>(&'a self, _workspace: &'a Path, _model: &'a str, system: &'a str, prompt: &'a str) -> Reply<'a, String> {
        Box::pin(async move { my_llm(system, prompt).await })
    }
}

se::host::install(Box::new(MyHost));
```

Every method has a default, so a host overrides only what it offers: `feature_enabled`, `require_feature`, `default_model`, `complete`,
`complete_with_images` and `wrap_untrusted`. Cascade's host is `harness/src/hosts.rs`.

Searching from Rust:

```rust
let results = se::search(workspace, &se::Query { text: "rust ownership".into(), ..Default::default() }).await?;
```

## Source map

| File | What it holds |
| --- | --- |
| `src/lib.rs` | Settings, queries, results, ranking and the search entry points |
| `src/server.rs` | The HTTP server: pages, sessions, rate limits, the image proxy |
| `src/main.rs` | The standalone `se` program |
| `src/host.rs` | The interface a host program implements to add AI |
| `src/engines.rs` | One function per search engine |
| `src/filters.rs`, `src/lists.rs` | The filter engine and the filter lists |
| `src/popular.rs` | The popularity ranking |
| `src/answers.rs` | Instant answers and bangs |
| `src/maps.rs` | Places and offline routing |
| `src/lens.rs` | Image metadata and hash lookups |
| `src/history.rs`, `src/cache.rs` | Encrypted search history and the short result cache |

## Tests

```sh
cargo test -p se
```

## License

License: BSD 3-Clause, see [LICENSE.md](../LICENSE.md). No warranty.
