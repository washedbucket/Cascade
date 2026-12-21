//! `cascade-studio-mcp`: Cascade Studio's work without the app, as a Model Context Protocol server on standard
//! input and output. An agent can model in 3D (one editing session that lives as long as the server), keep notes
//! (a vault of Markdown files with links and search), read PDFs and edit whiteboards. Files are read and written
//! only inside the folder the server runs in, which is also the notes vault. The tools live in `mcps/apps`.

use cascade_mcp_apps::{Reply, studio};
use extras::mcp::{Tool, image, inside, serve_stdio};
use serde_json::Value;
use session::Session;

fn main() -> std::io::Result<()> {
    let folder = std::env::current_dir()?;
    let tools: Vec<Tool> = studio::tools()
        .into_iter()
        .map(|t| Tool { name: t.name, description: t.description, schema: t.schema })
        .collect();
    let mut session = Session::new();
    serve_stdio("cascade-studio", env!("CARGO_PKG_VERSION"), &tools, |tool, arguments: &Value| {
        let resolve = |path: &str| inside(&folder, path);
        studio::call(&mut session, tool, arguments, &folder, &resolve).map(|reply| match reply {
            Reply::Png(png) => image(&png),
            Reply::Text(text) => text,
        })
    })
}
