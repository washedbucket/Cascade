# Cascade desktop app

The Cascade desktop app: chat with local and provider models, agents and coding agents, the model hub, training,
image, video and sound generation, Cascade Search (SE) and the browser, in one Tauri 2 window. The Rust side
(`src-tauri/`) is a thin layer of Tauri commands over the harness (`harness/`, the `cascade-cli` crate), which runs the
assistant, tools and the inference engine.

## Build

Install Rust stable and Node.js 20 or newer. On Windows also the WebView2 Runtime and the Visual Studio Build Tools
("Desktop development with C++"); on Linux the WebKitGTK 4.1 development packages Tauri lists.

```sh
cd frontend
npm ci
npx tauri build                     # installers in target/release/bundle/ at the repository root
npx tauri build -- --features cuda  # with the NVIDIA backend (CUDA Toolkit on PATH)
```

`CASCADE_CUDA_ARCH=sm_89` builds the CUDA kernels for one GPU generation only, which is much faster. During development,
`cargo run -p cascade-desktop` from the repository root starts the app against `dist/` (run `npm run prepare:dist`
first).

### Android and iOS

The same crate builds the phone and tablet apps (Tauri's mobile targets). `scripts/mobile.sh android` needs the
Android SDK (`ANDROID_HOME`), an NDK (`NDK_HOME`) and Java 17 and writes a universal APK; `scripts/mobile.sh ios` needs a
Mac with Xcode. The first run makes the native projects under `src-tauri/gen/`. On phones the workspace lives in the
app's private folder, the tray, updater and one-copy lock are left out (`src/mobile.rs` answers their commands), and
`mobile.js` turns the sidebar into a drawer, hides the window buttons and keeps the layout clear of notches.

## How it fits together

```text
interface (frontend/*.js, dist/index.html)
  -> Tauri commands (frontend/src-tauri/src/*.rs)
  -> harness (harness/src): sessions, tools, connectors, training, model routing
  -> inference engine (inference-engine/), SE (se/), the browser (browser/), extras
```

The desktop app builds to `cascade-desktop.exe` (`cascade-desktop` on Linux and macOS); the command-line interface is `cascade`, built from
`harness/`. Both use the same harness, so there is one runtime.

## Frontend

`index.html` is the page shell: base styles, markup and the core chat, composer and settings code. The scripts beside it (`bridge.js`, `shell.js`, `studio.js`, `frame.js` and the rest) connect it to the Rust runtime through Tauri commands and events and build the sidebar, title bar and pages on top of it.

`npm run prepare:dist` (also run by `tauri build`) writes `dist/index.html`, which is `index.html` with the script tags inserted before `</body>`, and copies the scripts, fonts and the terminal emulator next to it. `dist/` is generated and not tracked.

Without the Tauri CLI, build the release binary with the embedded frontend directly:

```powershell
node scripts/prepare-dist.mjs
cd src-tauri
cargo build --release --features tauri/custom-protocol
```

`CASCADE_WORKSPACE` points the application at a workspace other than the per-user default.

## Studio

The window follows Unsloth Studio's layout (`studio.js`, Figtree and Cascade Mono bundled): New chat, Model hub,
Library, Train, Code and a More menu in the sidebar; the model picker at the top left; a greeting above the composer; and
a **Run settings** panel (top right) with presets, the system prompt and sampling: temperature, Top P, Top K, Min P,
repetition and presence penalties and max tokens.

- **Model hub**: **Discover** searches Hugging Face with the model card, file picker, fit-on-this-computer hint and
  download; **On Device** lists every model on this computer. Point Cascade at any folder or file with **Open model folder**
  or **Open model file**; nothing is copied or downloaded again. LM Studio, Hugging Face cache, llama.cpp, Jan and
  GPT4All folders are found automatically (switch off with "Find other apps' models"). From the command line:
  `cascade model folder --add D:\models`.
- **Library**: every chat, code session and artifact, with pinned, search, sort and list or grid views.
- **Images**: Create, Edit and Inpaint (drag a box) on this computer with Cascade's own engine (`harness/src/imagegen/`, no
  outside program): SD 1.x/2.x/XL (Turbo, Lightning, inpainting models), SD3/3.5 and FLUX.1 dev/schnell, from
  safetensors (F16, BF16, FP8) or GGUF files. Text encoders and autoencoders are matched from the model's folder;
  one-click packs download a ready set. An OpenAI-compatible provider's image model still works too.
- **Video**: text to video with Wan 2.1 (1.3B, 14B) and Wan 2.2 A14B (high- and low-noise models), umT5-XXL and the
  Wan 2.1 autoencoder, written as H.264 MP4 with `rust-media-framework`. Wants a GPU for anything past short clips.
- **Profile**: name and picture, and stats counted from the chats on this computer (streaks, activity, top models).
- **Customize sidebar** (More menu or the profile menu): pin, unpin and drag to reorder the sidebar tabs.
- **Model Arena**: the same prompt to two models side by side, timed, with votes and a leaderboard.
- **Train**: Configure, Current Run and History tabs; LoRA presets with Simple and Advanced parameters, a run preview
  with your hardware, live loss, gradient norm, speed and time left.
- **Data Recipes**: PDFs, Office files, CSV, JSON, Markdown and text become a JSONL dataset (question-and-answer pairs
  written by a model, or plain text).
- **Export**: GGUF (Q4_0, Q8_0, F16) or safetensors, with a trained adapter merged in.

The installer adds "Open models in Cascade" to the Explorer menu of folders and opens `.gguf` and `.safetensors`
files with Cascade (`cascade-desktop.exe --models <path>`).

## Chat

- **Auto model.** Picking Auto in the model menu lets a router choose, for every message, which connected model answers (`src/model/router.rs`): small or local models for simple messages, code models for code, reasoning models for hard questions, a vision model for pictures, a long-context model for long documents. The router can be any model, local or on the user's own API key (a custom endpoint included); without one, or when it does not answer in 20 s, transparent rules decide. `/router` chooses the router, the models it may pick and a note per model. A provider's own router (`openrouter/auto`) can still be picked directly.
- **Response styles.** Normal, Concise, Explanatory, Learning and Formal, plus styles the user writes (the pencil next to the composer, or `/style`). The style is part of the system prompt and of the context breakdown.
- **Permission modes.** Shift+Tab in the composer cycles Ask before changes, Accept edits and Plan mode; `/plan` switches to Plan mode directly.
- **Context.** `/context` (or the ring next to the send button) shows the window as one bar and every part of it: Cascade's instructions, the mode, the style, project notes, tool guides, artifact and widget guides, safety rules, memories, summaries, your messages, replies and attached files, plus the largest messages and where auto-compaction starts.
- **Charts and diagrams.** Models can answer with ```chart (line, area, bar, pie, donut, scatter) and ```diagram blocks; `charts.js` draws them as SVG in the message, with the data copyable as CSV and the drawing saveable as SVG.
- **Plans as HTML.** Plans, architecture and design documents, specs and reports are written as self-contained HTML (artifacts in chat, `.html` files under `docs/` in Code and Cowork), so they can carry tables, charts and diagrams and still read like Markdown.
- **Native voice.** In a voice conversation with a model that hears and speaks itself (OpenAI's audio models, Qwen Omni, through OpenAI, OpenRouter or a compatible endpoint), the recording goes to the model as audio and its spoken answer is played back: no speech-to-text or text-to-speech in between. Other models keep the transcribe and read-aloud path.
- **Code review and debugging.** `/review` compares the branch with an up-to-date main (uncommitted work included) and hands the model a semantic diff: code first, large new functions outlined as their control flow, tests, docs and lock files collapsed. The model writes the review as an HTML artifact in the manner of Whiteboard (github.com/devdotfast/whiteboard): verdict, findings ranked with `file:line`, a diagram of the changed flow, the semantic diff in collapsible groups and a decision log. `/ultrareview` adds four independent reviewers run as subagents (correctness, security, performance and concurrency, tests and compatibility) and a pass that verifies each finding before it is reported. `/debug <what fails>` reproduces, isolates, fixes the root cause and adds a regression test (`src/review.rs`).
- **Local web index.** Every page the assistant reads is split into passages and kept in a small index on this computer (`src/crawl.rs`): deflated, encrypted segments, near-duplicate pages kept once by SimHash, BM25 over passages with a slight preference for recent pages. Web searches answer from it first, with the matching paragraph, and still ask the search engines. `/index <url>` (or `cascade index crawl <url> --pages 50 --depth 2`) crawls a site into it, honouring robots.txt, pausing between requests to a host and staying inside the network policy; `/index` shows its size and forgets a site or everything.
- **Memory network.** Memories are recalled by a small neural network that learns on this computer (`src/memory/neural.rs`): hashed word and character-trigram embeddings (so related words and typos match), a scorer that weighs keywords, meaning, the user's interests, recency, past usefulness and associative links, and Hebbian links between memories that help together. After every answer, recalled memories the reply used are positives and the rest negatives; the weights are sealed in the vault. Features, Memory network turns it off.
- **Self-learning browser.** The address bar ranks bookmarks, history and pages from the local web index with the same network, so pages on a topic come up even when the typed words are not in their title, shows what Cascade remembers about the topic, and learns from the suggestion you pick and from what you read.
- **No repeated tool calls.** A lookup the agent already made (a search, a fetch, a file read or listing, a code map query) whose answer cannot have changed is answered from the earlier result instead of running again; a file change makes file lookups run again. Any call repeated more than three times in one message is refused as a loop.

## Health and finance

- **Apple Health and Samsung Health.** Neither has a cloud API, so their exports are the connection: Apple's export.zip/export.xml (Health, your picture, Export All Health Data) and Samsung's personal-data folder, zip or CSV files. `src/wellness.rs` reads them (Apple's XML streams line by line, so multi-gigabyte exports work) into one row per day: steps, active energy, distance, resting and average heart rate, HRV, sleep, weight and workouts; when phone and watch both count steps, the larger source wins instead of the two being added. The data is sealed in the vault. The Health page shows 7-day trends and charts and imports more; the "Apple Health and Samsung Health" connector lets the assistant read summaries when the user allows it.
- **Binance.** A connector with a read-only API key (HMAC-signed requests) reads spot balances valued in US dollars and can copy them into the portfolio holdings; it never trades or withdraws. Binance.com, Binance US and Binance TR addresses are accepted.
- **Practice portfolios.** Virtual accounts with play money: buy and sell stocks, funds and crypto at live prices with a 0.1% fee, and follow value and return. On the Finance page and through the "Practice portfolio" connector for the assistant.

## Project memory, styles and interactive answers

- **Project memory (`/memory`).** Every project gets notes kept outside its code, in the Cascade folder and encrypted with your content: plans, decisions, to-dos, facts, gotchas, designs and session digests. A short brief of them goes into every chat in that project, and each /compact also saves its summary there, so plans and decisions survive /clear, /compact and new chats. The assistant saves and searches notes with the `project_note` tool and asks how the code fits together with `project_graph`: a knowledge graph of files, symbols, calls and imports, `NOTE:`/`WHY:`/`HACK:`/`shortcut:` comments and the notes that mention them, with every edge marked as extracted (stated in a source) or inferred, grouped into communities, with the most connected parts, shortest paths between two things and a ledger of deliberate shortcuts (`src/brain.rs`, `cascade brain …`). Plans and specs go there instead of into `.html` files in the project.
- **Focus and Lean code styles.** Focus puts the next action first, keeps steps short and ends with one next step. Lean code climbs a ladder before writing anything (does it need to exist, does the codebase, standard library, platform or an installed package already do it, can it be one line) and never cuts validation, error handling, security or accessibility.
- **Design starting points.** A design request for a known kind of product (bank, spa, crypto dashboard, clinic, SaaS landing page and more) starts from a matching design system, the mistakes that product must avoid and a pre-delivery checklist; the settled system is saved as the project's "Design system" note and later pages follow it (`src/design_rules.rs`).
- **Interactive answers (```ui).** The assistant can answer with components instead of prose: cards, images and galleries, stats, tables, itineraries with stops you can select and remove, suggestions you can add, a route map, forms, buttons and tabs (`genui.js`). What you change is told to the assistant with your next message, so it continues from the current state.
- **Projects.** A Projects button under New chat (or `/projects`, Ctrl/⌘ Shift P) keeps related chats together, as in Claude's app: each project has instructions, files every chat in it can read (text, code, PDF, Word, slides, sheets; long files are searched for the parts that fit the question) and its own memory of plans and decisions. Start a chat in a project, move an open chat into one, and see which project a chat belongs to on the chip above the composer (`src/projects.rs`, `projects.js`).
- **Parallel chats.** Each conversation answers on its own: while one is still answering you can switch to another and send there; a dot in the sidebar marks the chats that are answering. Messages sent to a chat that is busy wait for it alone.
- **Shortcuts and motion.** Ctrl/⌘ Shift F searches conversations, Ctrl/⌘ Shift C copies the last answer, Ctrl/⌘ Shift M opens project memory, Esc stops an answer, Ctrl/⌘ / (or `/shortcuts`) lists them all. Dialogs and docked cards open with short, calm motion that turns off with Animations: Off or the system's reduced-motion setting.
- **Plan dock and diagnostics.** The assistant's to-do list (`task_list`) and the commands it left running in the background show live above the composer, with progress, and the list stays with the conversation. The `diagnostics` tool runs the project's own checker (cargo check, tsc, ruff, go vet or mypy) in the sandbox and lists every error and warning by file and line, like an editor's problems panel.
- **3D scenes.** Requests for explorable 3D scenes get a direction-first brief: intent, silhouette and light before code, correct color management, named camera views, sourced facts, and a render check before calling it done.

## Temporary performance debug
