//! `cascade-media-mcp`: the media framework as a Model Context Protocol server on standard input and output, so
//! an agent can inspect and convert audio and video without FFmpeg. Files are read and written only inside the
//! folder the server runs in. The tools live in `mcps/apps`.

use cascade_mcp_apps::{Reply, media};
use extras::mcp::{Tool, image, inside, serve_stdio};
use serde_json::Value;

fn main() -> std::io::Result<()> {
    let folder = std::env::current_dir()?;
    let tools: Vec<Tool> = media::tools()
        .into_iter()
        .map(|t| Tool { name: t.name, description: t.description, schema: t.schema })
        .collect();
    serve_stdio("cascade-media", env!("CARGO_PKG_VERSION"), &tools, |tool, arguments: &Value| {
        let resolve = |path: &str| inside(&folder, path);
        media::call(tool, arguments, &resolve).map(|reply| match reply {
            Reply::Png(png) => image(&png),
            Reply::Text(text) => text,
        })
    })
}
