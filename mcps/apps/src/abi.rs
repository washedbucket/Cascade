//! Only built for WebAssembly. Exports the interface the MCP host calls: `mcp_alloc`, `mcp_free`, `mcp_tools`,
//! `mcp_call`, `mcp_out_pointer`, `mcp_out_length`.
//! The result of a call is left in one output buffer: text (kind 0), PNG bytes (kind 1) or an error message (kind 2).
//! The 3D editor's session lives in the module's memory, so the host keeps one instance per MCP session.
//! Files are the host's in-memory folder `/work`, kept with the session; `upload_file` and `download_file` move
//! bytes in and out of it (the stdio servers need neither, they share the client's disk).

use crate::{Reply, ToolDef};
use serde_json::{Value, json};
use std::cell::RefCell;
#[allow(unused_imports)]
use std::path::{Path, PathBuf};

struct State {
    out: Vec<u8>,
    #[cfg(any(feature = "scene", feature = "studio"))]
    session: session::Session,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        out: Vec::new(),
        #[cfg(any(feature = "scene", feature = "studio"))]
        session: session::Session::new(),
    });
}

const FILES: bool = cfg!(any(feature = "scene", feature = "studio", feature = "media"));
const WORK: &str = "/work";

fn resolve(path: &str) -> Result<PathBuf, String> {
    let path = Path::new(path);
    if path.components().any(|c| !matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir)) {
        return Err("the path must stay inside the folder".to_string());
    }
    Ok(Path::new(WORK).join(path))
}

fn transfer_tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "upload_file",
            description: "Put a file into the server's folder. `data` is base64; send large files in pieces with `append`.",
            schema: json!({ "type": "object", "properties": { "path": { "type": "string" }, "data": { "type": "string" }, "append": { "type": "boolean" } }, "required": ["path", "data"] }),
        },
        ToolDef {
            name: "download_file",
            description: "Get a file from the server's folder as base64.",
            schema: json!({ "type": "object", "properties": { "path": { "type": "string" } }, "required": ["path"] }),
        },
    ]
}

fn transfer(tool: &str, arguments: &Value) -> Result<Reply, String> {
    let path = resolve(crate::text(arguments, "path")?)?;
    let fail = |e: std::io::Error| e.to_string();
    if tool == "download_file" {
        return Ok(Reply::Text(base64::encode(&std::fs::read(path).map_err(fail)?)));
    }
    let data = base64::decode(crate::text(arguments, "data")?)?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(fail)?;
    }
    let append = arguments.get("append").and_then(Value::as_bool).unwrap_or(false);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(append)
        .truncate(!append)
        .open(path)
        .map_err(fail)?;
    std::io::Write::write_all(&mut file, &data).map_err(fail)?;
    Ok(Reply::Text(format!("{} bytes written", data.len())))
}

fn tools() -> Vec<ToolDef> {
    let mut all = Vec::new();
    #[cfg(feature = "draw")]
    all.extend(crate::draw::tools());
    #[cfg(feature = "scene")]
    all.extend(crate::scene::tools(true));
    #[cfg(feature = "studio")]
    all.extend(crate::studio::tools());
    #[cfg(feature = "media")]
    all.extend(crate::media::tools());
    if FILES {
        all.extend(transfer_tools());
    }
    all
}

fn dispatch(state: &mut State, tool: &str, arguments: &Value) -> Result<Reply, String> {
    let _ = &state;
    if !tools().iter().any(|t| t.name == tool) {
        return Err(format!("there is no tool named {tool}"));
    }
    if FILES && (tool == "upload_file" || tool == "download_file") {
        return transfer(tool, arguments);
    }
    #[cfg(feature = "draw")]
    if tool == "draw" {
        return crate::draw::call(arguments);
    }
    #[cfg(feature = "scene")]
    if crate::scene::tools(true).iter().any(|t| t.name == tool) {
        return crate::scene::call(&mut state.session, tool, arguments, &|p| {
            resolve(p).map(|p| p.display().to_string())
        });
    }
    #[cfg(feature = "studio")]
    if crate::studio::tools().iter().any(|t| t.name == tool) {
        return crate::studio::call(&mut state.session, tool, arguments, Path::new(WORK), &resolve);
    }
    #[cfg(feature = "media")]
    return crate::media::call(tool, arguments, &resolve);
    #[allow(unreachable_code)]
    Err(format!("there is no tool named {tool}"))
}

#[unsafe(no_mangle)]
pub extern "C" fn mcp_alloc(length: usize) -> *mut u8 {
    let mut buffer = Vec::<u8>::with_capacity(length.max(1));
    let pointer = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    pointer
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mcp_free(pointer: *mut u8, capacity: usize) {
    drop(unsafe { Vec::from_raw_parts(pointer, 0, capacity.max(1)) });
}

#[unsafe(no_mangle)]
pub extern "C" fn mcp_tools() -> u32 {
    let listing: Vec<Value> = tools()
        .iter()
        .map(|t| json!({ "name": t.name, "description": t.description, "inputSchema": t.schema }))
        .collect();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.out = Value::Array(listing).to_string().into_bytes();
        s.out.len() as u32
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mcp_call(
    tool: *const u8,
    tool_length: usize,
    arguments: *const u8,
    arguments_length: usize,
) -> i32 {
    let tool = String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(tool, tool_length) }).into_owned();
    let arguments: Value = serde_json::from_slice(unsafe { std::slice::from_raw_parts(arguments, arguments_length) })
        .unwrap_or(Value::Null);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let (kind, bytes) = match dispatch(&mut s, &tool, &arguments) {
            Ok(Reply::Text(text)) => (0, text.into_bytes()),
            Ok(Reply::Png(png)) => (1, png),
            Err(error) => (2, error.into_bytes()),
        };
        s.out = bytes;
        kind
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mcp_out_pointer() -> *const u8 {
    STATE.with(|s| s.borrow().out.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn mcp_out_length() -> usize {
    STATE.with(|s| s.borrow().out.len())
}

mod base64 {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
            for i in 0..4 {
                out.push(if i <= chunk.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
            }
        }
        out
    }

    pub fn decode(text: &str) -> Result<Vec<u8>, String> {
        let (mut out, mut n, mut bits) = (Vec::with_capacity(text.len() / 4 * 3), 0u32, 0);
        for c in text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
            let value = ABC.iter().position(|a| *a == c).ok_or("data is not base64")? as u32;
            n = (n << 6 | value) & 0xff_ffff;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((n >> bits) as u8);
            }
        }
        Ok(out)
    }
}
