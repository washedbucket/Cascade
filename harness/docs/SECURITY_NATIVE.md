# Native Security

Cascade separates model execution, tool execution, network access and extension loading. Each boundary is enforced in the Rust runtime that the CLI, TUI and desktop share; UI code only calls into it.

## Network

`network::check_url` is the single policy gate. Every Cascade-managed request (provider APIs, model downloads, mirrors, generic fetches) calls it before a request is built.

Public destinations require HTTPS, a policy decision (`deny`, `allow`, `allowlist`, `blocklist`), no embedded credentials, an ASCII hostname and a globally routable address. Loopback names (`localhost`, `*.localhost`) and IP literals in private, loopback, link-local, CGNAT, documentation, benchmarking, multicast, reserved, IPv4-mapped, NAT64, 6to4 and IETF-special ranges are rejected. IP literals are classified from the parsed URL host, so decimal, hexadecimal and bracketed forms cannot bypass the check.

Domain rules are normalized with IDNA (`bücher.de` becomes `xn--bcher-kva.de`) so allowlists and blocklists match the punycode host that the URL parser produces. Invalid rules are rejected instead of silently ignored.

The shared HTTP clients install a resolver that re-checks every resolved address at connection time, which removes the gap between a pre-flight DNS check and the actual connection (DNS rebinding). Clients ignore proxy environment variables and never follow redirects on their own. Provider requests treat a 3xx response as an error; model downloads and research fetches follow redirects themselves and re-apply the policy to every hop. Response bodies are size-limited before JSON parsing.

Loopback access is a separate destination class with its own client. It is used only for local-capable providers (`ollama`, `openai-compatible`) whose base URL is a loopback address, so a local model server keeps working when public network access is denied. LAN and link-local addresses are never reachable through this path.

## Research fetching

`network::fetch::Fetcher` is how Cascade reads the web for research and for flow `http.request` GET nodes. It exists to keep research fast without spending the user's bandwidth, and every rule below reduces bytes on the wire or bytes handed to the model without widening what the network policy allows.

- Responses are requested with gzip, Brotli, zstd and deflate accepted and are decoded as they stream. The byte cap counts decoded bytes, so a compression bomb stops at the cap. Model downloads send `Accept-Encoding: identity` so byte ranges and resume offsets keep meaning what they say.
- A page is cached only when the server allows it and supplies a validator or a freshness lifetime. A fresh entry is served with no request at all. A stale entry is revalidated with `If-None-Match` and `If-Modified-Since`, and a `304 Not Modified` costs only headers. `no-store` responses are never written. Entries are sealed in the vault like chats, because the list of pages someone researched is as private as the questions they asked, and the cache is pruned oldest first above 64 MiB.
- Research reads stop at 512 KiB of decoded body by default and mark the page as truncated. The type is checked from the headers before the body is read, and anything that is not text, such as images, video, PDF or archives, is refused without downloading its body.
- URLs are canonicalized before lookup: the fragment and known tracking parameters (`utm_*`, `fbclid`, `gclid` and similar) are dropped and every other query parameter is kept in order. Identical URLs requested concurrently in one run share a single request.
- HTML is reduced to text before it reaches the model: scripts, styles, SVG, templates, frames and comments are removed and entities are decoded. That is fewer tokens to read, so the model also answers sooner.
- Each run carries a request budget and a byte budget. A URL the policy denies is refused before it is counted, so a denied request never spends budget.
- Redirects are followed only within the same host, where a leading `www.` is ignored, and never across schemes. A redirect to another host is reported with its target instead of being followed, so the caller has to request that host explicitly and the policy is applied to it as a new destination.
- Flow GET nodes use the same fetcher with freshness disabled, so automation always revalidates and never acts on a stale copy, while an unchanged resource still costs only a `304`.

`cascade network fetch <url>...` runs the fetcher from the command line with `--max-kb`, `--budget-mb`, `--concurrency`, `--no-cache` and `--raw`, and prints each page with its origin (`Network`, `Revalidated`, `Fresh` or `Memo`) and the run's usage.

Measured against live sites with the policy set to `allowlist rust-lang.org`, five URLs in one command: `www.rust-lang.org`, `doc.rust-lang.org/book/`, `www.rust-lang.org/?utm_source=x`, an SVG logo and `blog.rust-lang.org`. The first run received 137,563 decoded bytes over four requests. The tracking-parameter URL was answered from the in-flight copy of the home page, and the SVG was refused from its headers. The model received 20,797 characters of text from 137,563 bytes of HTML. Running the same command again received 0 bytes and made one request, for the SVG's headers; the three pages came from the cache as fresh. Received bytes are measured after decoding. The compressed size on the wire is smaller whenever the server compresses, but the HTTP client does not expose it, so no figure is claimed for it.

## Model web tools

The model can call `web_search` and `web_fetch`. It only writes a tool line; the runtime parses it, reviews it, and makes the request. The order is fixed: model intent, review, network policy, request.

When a call runs:

| Permission mode | Normal call | Call that repeats earlier user text, or carries a long random value | Call that carries a known credential shape or a secret environment value |
| --- | --- | --- | --- |
| Auto-accept edits | runs | asks | denied |
| Bypass | runs | asks | denied |
| Manual | asks | asks | denied |
| Plan | asks | asks | denied |

Bypass does not skip the review. The workspace network policy is still the ceiling: with the default `deny` policy every call is denied and the model is told why.

What leaves the machine is fixed per tool. `web_search` sends only the search words. `web_fetch` sends only the URL: GET, no body, no cookies, no credentials, no referrer. Each call is bounded: 4 calls per reply, 4 URLs per fetch, 6 tool rounds, 24 requests and 8 MiB per message, 384 KiB per page.

Private search:

- Each search draws a random browser profile (user agent and language header) and sends the query to 2 of 3 engines (DuckDuckGo lite, Brave, Wikipedia), chosen at random. Over many searches no single engine sees every query.
- Each search uses a new HTTP client, so its connections are not reused by the next search. Nothing sends cookies or a referrer.
- Results from both engines are merged by URL and ranked by how many engines returned them and at what position. Wikipedia counts half.
- Repeated queries are answered from a 10-minute in-memory memo. Search history is never written to disk.
- `cascade network search <words>` shows the profile, the engines, each engine's bytes and the merged results.

Leak review, run before any request is built:

- Known credential shapes (Anthropic, OpenAI, GitHub, GitLab, Slack, Stripe, Google, AWS, Hugging Face, JWT, PEM private keys) and the values of environment variables whose names contain KEY, TOKEN, SECRET, PASSWORD, CREDENTIAL, AUTH or COOKIE. These are checked in both raw and percent-decoded form, and the call is denied.
- Long mixed-case random strings, which could be credentials or document ids. The user is asked.
- Any 32-character run of earlier user messages (case and punctuation ignored, links excluded) repeated in a query or URL. This is how a prompt-injected page would push pasted private text out. The user is asked, in every mode.

Fetched content:

- Results reach the model inside `<untrusted>` blocks.
- Secrets in the content are redacted.
- `<tool` and `<untrusted` sequences inside the content are escaped, so a page cannot close its block or issue a tool call. Only lines the model writes itself are parsed as calls.

Approvals:

- The terminal UI asks with `y`/`n`.
- The desktop `chat` command returns an `approval` with an unguessable id and exactly what would be sent. `answer_tool(session_id, approval_id, allow)` continues the turn.
- The id is bound to the session, expires after 10 minutes and works once.

Not covered, stated plainly:

- The TLS fingerprint is rustls, not a browser's, so a determined engine can tell Cascade from a browser.
- DNS goes through the system resolver.
- The public IP address is not hidden; there is no proxy or Tor routing.
- No decoy queries are sent, because they would cost the user bandwidth.
- The repeat check catches verbatim text, not paraphrase.
- The credential check is pattern-based.
- A live end-to-end run against a real model provider was not performed. The tool loop is covered by tests against a local fake provider, and the search engines were queried live.

## Untrusted images, video and projectors

- **Vision projector files** go through the same bounded GGUF parser as models. Before any weight is used, every tensor shape is checked against the metadata: patch embedding, positions, every attention and FFN matrix, and projector widths. The patch grid is capped at 64x64.
- **Images:**
  - The format is taken from the file's magic bytes, and only PNG, JPEG, GIF and WebP are accepted.
  - Decoding uses pure-Rust decoders with limits of 16384 px per side and 512 MiB of decoder allocation, so a 60000x60000 PNG header is refused before allocation.
  - Files are capped at 256 MiB.
- **Animations** are scanned frame by frame without keeping frames: at most 20,000 frames are scanned and at most 64 are kept.
- **Video containers** are parsed and decoded by Cascade's own Rust media framework; no outside program runs. Edits take plain file names inside the folder (no leading `-`, no `..`, no schemes), never overwrite an existing file, and refuse clips longer than half an hour so a decode cannot exhaust memory.
- **Embedding rows** passed to the language model must be whole rows of the model width and finite, so a broken projector cannot push NaN into the KV cache.

## Providers

Providers are created through `api::upsert`, which validates the id, base URL (transport and destination class), model name and the API key environment variable name. Credentials are read from the environment at request time and are never written to configuration. The variable name must look like a key or token variable so a tampered provider cannot forward arbitrary environment values such as `PATH` to its host. A provider file that fails validation disables the offending provider instead of breaking the whole store.

## Permissions

`config::apply_update` is the single path for configuration changes coming from the UI. Switching to `bypass` requires an explicit confirmation flag, plugin grants cannot be written through it, and the mirrored network mode is always taken from the network policy file, which is the source of truth.

`tools::ToolPolicy::for_permission` maps the permission mode to capabilities: `plan` and `manual` are read-only (manual approval is not available yet, so protected actions are denied), `auto-accept-edits` adds writes, and only `bypass` enables execution.

## Sandbox

Process execution always goes through `security::Sandbox`. Linux uses bubblewrap when available: new PID/IPC/UTS/user/cgroup namespaces, dropped capabilities, read-only system trees, private `/tmp`, a workspace bind mount (read-only unless writes are granted) and no network namespace unless the policy is `allow`. The systemd backend is used only when Cascade runs as root with the system manager, because user-manager sandboxing properties are not guaranteed to be enforced. Sandboxed processes start with a cleared environment so API keys are not inherited.

When no backend can guarantee isolation (including Windows and macOS today) execution fails closed. The argv validator rejects shells, interpreters and privilege tools as defense in depth; it is not the security boundary.

## Skills and plugins

Built-in skills and plugins are compiled from the YAML files in `skills/` and `plugins/builtin/`. Custom extensions in `.cascade/skills` and `.cascade/plugins` are validated individually and skipped with an error when invalid, so one broken extension cannot disable the catalog.

Custom skills cannot use a built-in mode or name and may only reference known tools. Custom plugins cannot reuse built-in names, tools or commands, may only declare known permissions, and receive no permissions until the user grants them in `plugin_grants`. The `builtin` flag cannot be set from a manifest. Manifests must be regular files under 256 KiB.

## Sessions and files

Session ids are validated before they are used in a path. Configuration, provider, policy, mirror and flow files are written atomically through a unique temporary file and rename. Model filenames are rejected when they contain separators, alternate data stream syntax, control characters or Windows device names.

## Encrypted chats

Every chat and the chat index are sealed with XChaCha20-Poly1305 before they reach the disk. Each record is encrypted under a fresh random 256-bit key, generated again on every save, and that key is wrapped by the vault key. The associated data names the record's purpose and session id, so a chat file copied over another chat's file, a chat file presented as the index, a flipped bit or a truncated file all fail authentication rather than loading. No plaintext hash of a chat is stored, because a hash of predictable content lets anyone test guesses against it; the Poly1305 tag is the integrity check.

The vault key lives in `.cascade/vault/master.key`. On Windows it is protected with the Data Protection API for the signed-in user, so copying the `.cascade` folder to another account or machine does not copy a usable key. On other platforms it is an owner-only file, which protects against other local users but not against someone with the same account; an OS keychain backend is not implemented yet. The key is created once through a no-replace link and read back before first use, and it is never regenerated or overwritten: an unreadable key stops Cascade instead of orphaning every existing chat.

Plaintext chats from earlier versions migrate on first read. The encrypted copy is written, read back and compared before the plaintext file is removed, and a plaintext file that does not parse is left where it is.

`cascade vault backup --out <file> --passphrase-env <VAR>` writes a recovery file that wraps the vault key under Argon2id (64 MiB, 3 iterations) of a passphrase of at least 12 characters, read from an environment variable so it never lands in shell history. `cascade vault restore --from <file> --passphrase-env <VAR>` installs it into a workspace that has no key, reports when the key is already present and identical, and refuses to replace a different one.



### Rotating content keys

Since the second record format (`SNOWBOX2`) a record's key is not wrapped by the vault key itself but by a *data key*: a keyed SHA-256 of the vault (root) key and a random 128-bit generation, which the record's header names. Every start and every exit of Cascade Desktop and Cascade Studio begins a new random generation and rewraps the header of every record under `.cascade`, the notes vault and the Cascade Projects folder (`cascade vault rotate` does it by hand); bodies are not re-encrypted. A data key that leaked from memory during one run opens nothing written or rewrapped after it, and the user is never asked for a password. Records keep opening whichever generation sealed them, older `SNOWBOX1` records still open under the root key, and a recovery file restores everything because every data key derives from the root key.

Content files go through `vault::at_rest`: chats, pictures, artifacts, 3D models, memory and notebooks were already records; notes in the default vault and every file saved into Cascade Projects from Studio (photo, video, UI, 3D and notes projects) are now encrypted too, and Studio deletes the pictures and models it staged for the AI on exit. Files saved anywhere else stay plain so other programs keep reading them, and a notes vault the user picks (an existing Markdown vault) is left as plain Markdown.

## Model files

A model is installed only when its filename ends in `.gguf` or `.safetensors`. Without `--sha256` the URL must be on `huggingface.co` or `hf.co`, matched by DNS label rather than by substring, and mirrors are consulted only when a digest was supplied, so a mirror can never substitute a file nobody vouched for. When the trusted host publishes the file's digest in `X-Linked-Etag` on its first response, that digest is enforced as well.

Downloads are streamed through a buffered writer, bounded to 1 TiB, resumed only when the server returns a matching strong validator (`If-Range`) for the same URL, and never overwrite an existing model. Every download is hashed. The staged file must then parse as the format its name claims before it is renamed into place: a GGUF file needs tensors and an architecture, and a safetensors file must keep every tensor's data offsets inside the file. A file that fails is deleted. A provenance record next to the model stores the requested URL, the URL that served it, the SHA-256, whether that digest was verified and against what, the format, the architecture and the tensor count.

## Untrusted model parsing

The GGUF parser works on a read-only mapping and never trusts a declared size. Counts, string lengths, array lengths and dimensions are capped before use, element counts and offsets use checked arithmetic, every tensor range is checked against the file length, alignment must be a power of two, and duplicate metadata keys or tensor names are rejected so two readers cannot disagree about which tensor is meant. Metadata allocation is charged against a 512 MiB budget as it is parsed, which stops a small file from demanding gigabytes through a long array of one-byte values. A test mutates and truncates a valid file 4000 times and requires every result to be either an error or a model whose derived values compute without overflow.

## Surface checklist

The classes of vulnerability reported against Ollama, and where Cascade stands on each:

| Class | Cascade |
| --- | --- |
| SSRF through a model pull | every URL passes the shared network policy; the resolver rejects non-global addresses at connect time, including 169.254.169.254 and IPv4-mapped IPv6 forms |
| SSRF through a redirect | model downloads re-check the policy on every hop and resolve through the same guarded resolver; provider requests do not follow redirects at all |
| GGUF out-of-bounds read | bounds-checked reader over a read-only map, checked offsets, tensor ranges validated against the file length |
| Uncontrolled GGUF allocation | per-field caps plus a 512 MiB metadata allocation budget |
| Code execution through model processing | parsing is data-only; no model file can name code, templates are not executed, and non-model file types are refused at install |
| CORS wildcard | no HTTP listener exists; the desktop webview CSP allows only the app itself and its IPC bridge, enforced by a test |
| Unauthenticated API | no network listener exists anywhere in `src` or the desktop crate, enforced by a test that fails if one is added |
| Model poisoning | untrusted hosts require a digest, mirrors require a digest, published digests are enforced, provenance is recorded |
| Unauthorized delete | deletion is reachable only through the local CLI and the desktop IPC bridge; flow deletion refuses anything that is not a regular file |
| Information disclosure | no remote surface exists to disclose through; local errors may name local paths |
| Resource exhaustion | response bodies capped at 16 MiB, downloads at 1 TiB, parser allocation budgeted, sessions and vault records capped at 256 MiB |
| Cross-host token exposure | credentials are attached only to requests for a provider's pinned domain, and redirects are never followed with them |
| Path traversal | validated ids and filenames, canonicalized workspace paths checked against the root after symlink resolution |
| CSRF or URL-driven tool execution | no listener to receive a request; the webview cannot load remote content |
| Third-party requests at startup | none; network access happens only when a command or the user asks for it |
| Chat exfiltration | chats are encrypted at rest; providers are pinned to their domains and the default network policy is deny |

Still open: flow execution records in `.cascade/flows/runs.json` are not yet encrypted, the vault has no macOS Keychain or Linux secret-service backend, and a symlink swapped in between path validation and use is not defended against.
