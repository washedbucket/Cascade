//! `cascade-3d-mcp`: Cascade's own 3D editor as a Model Context Protocol server, in the shape of the Blender MCP:
//! scene and object info, create/modify/delete, materials, a batch of editor commands that is undone as a whole
//! when one fails, import/export, and a viewport screenshot drawn with Nrl. A model with no 3D of its own works on
//! the scene through these calls. One editing session lives as long as the server; files stay inside the folder
//! the server runs in.
//!
//! fn run(session: &mut Session, name: &str, args: Value) -> Result<Value, String>:
//! Runs one editor command and returns the JSON meta of its reply (the geometry after it is left out).
//!
//! fn object_id(session: &Session, arguments: &Value) -> Result<u32, String>:
//! The id of an object named by `id` or `name`.
//!
//! fn screenshot(session: &Session, view: &str, width: u32, height: u32) -> Vec<u8>:
//! Draws the visible objects from `view` (front, back, left, right, top, bottom, or the default three-quarter
//! view), orthographic and fitted to the scene, flat-shaded in material colors with a depth buffer, and returns a
//! PNG.
//!
//! fn set_material(session: &mut Session, id: u32, arguments: &Value) -> Result<(), String>:
//! Gives every face of object `id` a material: the one `arguments.material` names, or a new one; then sets the
//! color and surface values given.
//!
//! The tools themselves live in `mcps/apps` (see docs/mcps/apps/src); this program only serves them on standard input and output.

use cascade_mcp_apps::{Reply, scene};
use extras::mcp::{Tool, image, inside, serve_stdio};
use serde_json::Value;
use session::Session;

fn main() -> std::io::Result<()> {
    let folder = std::env::current_dir()?;
    let tools: Vec<Tool> = scene::tools(true)
        .into_iter()
        .map(|t| Tool { name: t.name, description: t.description, schema: t.schema })
        .collect();
    let mut session = Session::new();
    serve_stdio("cascade-3d", env!("CARGO_PKG_VERSION"), &tools, |tool, arguments: &Value| {
        let resolve = |path: &str| inside(&folder, path).map(|p| p.display().to_string());
        scene::call(&mut session, tool, arguments, &resolve).map(|reply| match reply {
            Reply::Png(png) => image(&png),
            Reply::Text(text) => text,
        })
    })
}
