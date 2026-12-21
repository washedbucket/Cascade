//! The tools of the drawing and 3D-editor MCP servers as a library, so they run in two places: natively inside
//! `cascade-nrl-mcp` and `cascade-3d-mcp`, and as WebAssembly modules inside the MCP host in the deployment repository
//! (`mcp.cascade-rs.com`). Features `draw`, `scene`, `studio` and `media` choose the apps; a module is built with one of them.
//!
//! `ToolDef` is a tool's name, description and JSON schema. `Reply` is text or the bytes of a PNG; each caller turns it
//! into its own wire form (the stdio servers use `extras::mcp::image`, the host makes base64 itself).
//! `build.sh <folder>` builds `draw.wasm`, `3d.wasm`, `studio.wasm` and `media.wasm` for `wasm32-wasip1` into the folder.

use serde_json::Value;

#[cfg(target_arch = "wasm32")]
mod abi;
#[cfg(feature = "draw")]
pub mod draw;
#[cfg(feature = "media")]
pub mod media;
#[cfg(feature = "scene")]
pub mod scene;
#[cfg(feature = "studio")]
pub mod studio;

pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
}

pub enum Reply {
    Text(String),
    Png(Vec<u8>),
}

#[allow(dead_code)]
pub(crate) fn text<'a>(arguments: &'a Value, name: &str) -> Result<&'a str, String> {
    arguments.get(name).and_then(Value::as_str).ok_or_else(|| format!("the argument {name} is missing"))
}

#[allow(dead_code)]
pub(crate) fn capped(mut text: String, limit: usize) -> String {
    if text.len() > limit {
        let mut cut = limit;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        text.push_str("\n[cut]");
    }
    text
}
