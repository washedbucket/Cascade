# plugins

Ready-made MCP plugins for cascade-browser, one zip per agent: `cascade-browser-claude-plugin.zip` (Claude Code), `cascade-browser-codex-plugin.zip` (Codex), `cascade-browser-cursor-plugin.zip` (Cursor), `cascade-browser-gemini-plugin.zip` (Gemini CLI, extension format), `cascade-browser-kimi-plugin.zip` (Kimi Code), `cascade-browser-opencode-plugin.zip` (OpenCode: merge `opencode.json`) and `cascade-browser-pi-plugin.zip` (Pi: copy the entry of `mcp.json` into `~/.pi/agent/mcp.json`). Each holds that agent's manifest and the MCP server entry. Unzip into the agent's plugin folder.


Ask whether the Cascade browser shield would block a request.

Needs `cascade-browser-proxy` on PATH. The plugin starts it as `cascade-browser-proxy --mcp`.
