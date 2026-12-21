# Cascade MCP servers

Model Context Protocol servers for the parts of Cascade an agent can use without the apps. Each speaks on standard
input and output, and reads and writes files only inside the folder it is started in.

| Program | What the agent gets |
| --- | --- |
| `cascade-media-mcp` | The media framework: `media_info`, `audio_convert` (to mp3, aac, m4a, opus, flac, wav), `video_frames` (frames of a video as pictures) |
| `cascade-studio-mcp` | Cascade Studio: `scene` (the 3D editor, one session), `notes_list`, `notes_read`, `notes_write`, `notes_search`, `notes_context` (the folder is the notes vault), `pdf_info`, `pdf_text`, `board_outline`, `board_edit` (whiteboards) |
| `cascade-3d-mcp` | Cascade's own 3D editor, shaped like the Blender MCP: `get_scene_info`, `get_object_info`, `create_object`, `modify_object`, `delete_object`, `set_material`, `execute_code` (a list of editor commands, undone as a whole when one fails), `get_viewport_screenshot` (a PNG drawn without a GPU), `import_model`, `export_model`, `save_project`, `open_project` |
| `cascade-nrl-mcp` | Nrl, the native renderer: `draw` (rects, circles, ellipses, paths and text to a PNG) |

Other parts carry their server in their own program: `se --mcp`, `cascade-browser-proxy --mcp`,
`gitx mcp`, `cascade graph mcp`, `cascade engine mcp` (local models: `generate`, `describe`, `devices`), `minis mcp` (images, import, run), `lwlaf mcp` (the `lwlaf` commands) and `cascade-ide mcp` (the project's
databases: `sources`, `query`, `tables`).

```json
{
  "mcpServers": {
    "cascade-media": { "command": "cascade-media-mcp" },
    "cascade-studio": { "command": "cascade-studio-mcp" },
    "cascade-3d": { "command": "cascade-3d-mcp" },
    "cascade-nrl": { "command": "cascade-nrl-mcp" }
  }
}
```

Build: `cargo build --release -p cascade-mcps`. License: BSD 3-Clause, see [LICENSE.md](../LICENSE.md).

The drawing and 3D tools also run as WebAssembly modules (`mcps/apps`, `sh mcps/apps/build.sh <folder>`) in the MCP host at
`mcp.cascade-rs.com` (see the deployment repository, `mcp/`), which needs no sign-in.
