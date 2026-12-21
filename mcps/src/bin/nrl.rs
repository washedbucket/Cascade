//! `cascade-nrl-mcp`: Nrl, Cascade's native renderer, as a Model Context Protocol server: an agent sends a list of
//! drawing operations and gets the picture back as a PNG. No GPU and no window are needed.
//!
//! fn path(d: &Value) -> Result<Path, String>:
//! A path from `d`, a list of steps such as ["M", x, y], ["L", x, y], ["Q", cx, cy, x, y], ["C", c1x, c1y, c2x, c2y, x, y], ["Z"].
//!
//! The tools themselves live in `mcps/apps` (see docs/mcps/apps/src); this program only serves them on standard input and output.

use cascade_mcp_apps::{Reply, draw};
use extras::mcp::{Tool, image, serve_stdio};
use serde_json::Value;

fn main() -> std::io::Result<()> {
    let tools: Vec<Tool> = draw::tools()
        .into_iter()
        .map(|t| Tool { name: t.name, description: t.description, schema: t.schema })
        .collect();
    serve_stdio("cascade-nrl", env!("CARGO_PKG_VERSION"), &tools, |_, arguments: &Value| {
        draw::call(arguments).map(|reply| match reply {
            Reply::Png(png) => image(&png),
            Reply::Text(text) => text,
        })
    })
}
