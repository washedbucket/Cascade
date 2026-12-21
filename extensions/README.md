# Cascade extensions

Each one asks the Cascade API on this computer (`http://127.0.0.1:8686`, started by the app or `cascade serve`) with a
key made in the app's API gateway screen. The first request of a new program waits for approval in the app, unless the
key is trusted.

| Folder | What it is | Build or install |
|--------|------------|------------------|
| `vscode` | "Cascade: Open" (Cascade in an editor tab) and "Cascade: Ask" on the selection | `npx @vscode/vsce package` |
| `jetbrains` | "Ask Cascade" in the editor and Tools menus | `gradle buildPlugin` (JDK 21) |
| `blender` | A sidebar panel in the 3D view | zip the `cascade` folder, then install it as an add-on |
| `browser` | Cascade in a tab (type `cascade` in the address bar) and a Chrome and Firefox popup | load the folder, then `cascade-bridge install --chrome <extension id>` |
| `slack` | The `/cascade` command | create an app from `manifest.json`, then run `cascade-bridge slack` |
| `bridge` | `cascade-bridge`, the Rust host behind the browser and Slack ones, and the ACP agent | `cargo build --release -p cascade-bridge` |

Slack needs `SLACK_APP_TOKEN` (an app-level token with `connections:write`), `SLACK_ALLOWED_USERS` (member IDs) and
`CASCADE_API_KEY`.

## The app inside the browser and VS Code

`python extensions/build.py` copies the WebAssembly app into `browser/app` and `vscode/app` (see the script for what
it needs built first). Run it before loading the browser extension or packaging the VS Code one. It needs no Cascade on
this computer. Chrome keeps `chrome://` addresses for itself, so the way in is the address bar keyword: `cascade`,
then Space or Tab, then Enter. The link `cascade/`
(with the slash, so the browser takes it for an address) opens it too.

## JetBrains AI chat (ACP)

`cascade-bridge acp` is an [Agent Client Protocol](https://agentclientprotocol.com) agent, so Cascade can be picked as
an agent in the AI chat of a JetBrains IDE. Choose *Add Custom Agent* there and put the contents of
[`jetbrains/acp.json`](jetbrains/acp.json) into the file it opens (`~/.jetbrains/acp.json`), with your key and the full
path of `cascade-bridge` if it is not on PATH. It answers with text only: it does not edit files or run tools.
