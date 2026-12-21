# Cascade harness

The harness is everything around the model: the assistant's turn loop and tools, sessions and memory, connectors and
MCP servers, skills, plugins and mods, model routing between local models and providers, training, image, video and
sound generation, and the `cascade` terminal app. The desktop app (`frontend/`) and the AI build of Cascade Studio
use it as a library; its package name is `cascade-cli` and its library is `cascade_cli`, kept from the project's earlier
name, Cascade.

## Run it

```sh
cargo run --release -p cascade-cli -- ui                    # the terminal interface
cargo run --release -p cascade-cli -- run model.gguf "Hi"   # one answer from a local model
cargo install --path harness                             # puts cascade on PATH
```

The most used commands:

| Command | What it does |
| --- | --- |
| `cascade ui`, `cascade chat` | The terminal interface; a plain chat |
| `cascade run <model> "<prompt>"` | One answer from a local model, with `--stats`, `--draft`, `--helper`, `--image`, `--video` |
| `cascade model ...` | List, download, add folders of, and test models |
| `cascade api ...` | Provider accounts (OpenAI, Anthropic, Google, Mistral, DeepSeek, OpenRouter, Ollama, ElevenLabs, any OpenAI-compatible server) |
| `cascade engine ...` | Inspect, benchmark, profile, convert and prune models (see `inference-engine/README.md`) |
| `cascade serve [--port 8686]` | The OpenAI-compatible API without the app, until Ctrl-C. On a server with several GPUs, start one copy per GPU (`CUDA_VISIBLE_DEVICES=0 cascade serve --port 8687`, `CUDA_VISIBLE_DEVICES=1 cascade serve --port 8688`, ...), add each as an OpenAI-compatible provider with `cascade api add`, and join them in a combined model with the balance strategy so requests take turns across the GPUs |
| `cascade start <agent>` | Claude Code, Codex, OpenCode, Aider, Qwen Code or Goose on any model Cascade runs or reaches |
| `cascade image ...`, `cascade audio ...` | Pictures and video from text; speech, voices, music and stems |
| `cascade train ...`, `cascade agent ...` | Fine-tuning, adapters, distillation, Cascade Mini |
| `cascade skill ...`, `cascade flow ...` | Skills and automation flows |
| `cascade graph ...`, `cascade brain ...` | The code graph and the project memory. `cascade graph mcp` serves the code graph to any agent as an MCP server (find, api, trace, grep, map) |
| `cascade index ...` | The local web index |
| `cascade remote ...` | Remote servers over SSH |
| `cascade network ...`, `cascade sandbox ...`, `cascade vault ...` | The network policy, the command sandbox, the encrypted key store |
| `cascade profile ...` | Customising the installed apps without rebuilding them |
| `cascade doctor`, `cascade status` | Health checks |

`cascade <command> --help` lists every option.

## Documentation

| Document | What it covers |
| --- | --- |
| docs/API_PROVIDERS.md | Provider accounts and how requests are sent |
| docs/AUTOMATION.md | Flows, routines and triggers |
| docs/PROFILES.md | Profiles: changing the apps without rebuilding them |
| docs/SECURITY_NATIVE.md | The network policy, sandbox, vault, prompt-injection guard and audit log |
| docs/TRAINING.md | Fine-tuning, adapters and export |
| docs/CASCADE_MINI.md | Cascade Mini, the built-in trainable agent model |
| `docs/history/` | Earlier audits, kept for reference |

## Source map

| Path | What it holds |
| --- | --- |
| `src/tools/` | The assistant's turn loop (`agent.rs`) and its tools: files, terminal, web, computer use, documents |
| `src/session/`, `src/context.rs`, `src/memory/`, `src/brain.rs` | Chats, context building, memory and the project memory |
| `src/model/` | The model catalog, capabilities, routing between models, adapters to local models and providers |
| `src/api/` | Provider accounts and the HTTP clients for each provider's format |
| `src/gateway.rs` | The local API that answers OpenAI, Anthropic and Responses requests with any model (for coding agents) |
| `src/connectors/` | Built-in connectors, OAuth sign-in, device connectors and MCP servers |
| `src/skills/`, `src/extensions/`, `src/commands.rs`, `src/mods.rs`, `src/profile.rs` | Skills, plugins, slash commands, mods and profiles |
| `src/security/` | Permissions, the sandbox, the prompt-injection guard, audit and restore points |
| `src/config/`, `src/features.rs` | Settings and feature switches |
| `src/train/` | Training, adapters, distillation and Cascade Mini |
| `src/imagegen/`, `src/audiogen/`, `src/shapegen.rs` | Pictures and video, sound, and 3D from text or images |
| `src/voice.rs` | Speech in and out |
| `src/flow/`, `src/routines/` | Automation |
| `src/crawl.rs`, `src/explore.rs`, `src/browsing.rs` | The local web index, research and saved logins |
| `src/hosts.rs` | Connects SE and the browser to the harness's models and settings |
| `src/network.rs`, `src/vault.rs`, `src/vision/` | Thin layers over `extras` and the inference engine |
| `src/ui/` | The terminal interface |
| `plugins/`, `skills/` | Built-in plugin and skill manifests, compiled into the binary |
| `assets/` | Tokenizer files for the image models |

Paths such as `cascade_cli::engine`, `cascade_cli::se` and `cascade_cli::browser` still work: the harness re-exports the
crates they moved to.

## Tests

```sh
cargo test -p cascade-cli
```

## License

License: BSD 3-Clause, see [LICENSE.md](../LICENSE.md). No warranty.
