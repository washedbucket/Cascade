//! The tools of `cascade-studio-mcp`: one 3D editor session, a notes vault (the server folder), PDF reading and
//! whiteboards. `call` gets the vault folder and a `resolve` function that keeps paths inside it.

use crate::{Reply, ToolDef, capped, text};
use cascade_notes::Vault;
use serde_json::{Value, json};
use session::Session;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use whiteboard::Board;

/// The most text one call hands back to the model.
const REPLY: usize = 64 << 10;

fn fail(error: impl std::fmt::Display) -> String {
    format!("{error:#}")
}

pub fn tools() -> Vec<ToolDef> {
    let path = json!({ "type": "string", "description": "A file path relative to the folder the server runs in." });
    let string = json!({ "type": "string" });
    let schema = vec![
        ToolDef {
            name: "scene",
            description: "Run one command of the Cascade 3D editor and get the scene's state back. Commands and their arguments: \
state {}; new {}; undo {}; redo {}; \
add {kind: cube|plane|circle|sphere|cylinder|cone|ico_sphere|grid|torus, size|radius|depth|verts|segments|rings, location: [x,y,z]}; \
mode {mode: object|edit, select: vert|edge|face}; select {how, ids}; select_all {action: all|none|invert|grow|shrink|linked}; \
transform {kind: move|rotate|scale, vector: [x,y,z], axis: [x,y,z], angle: degrees, pivot: [x,y,z], commit: true}; \
edit {op: extrude|inset|bevel|loop_cut|subdivide|merge|dissolve|fill|bridge|flip|shade|duplicate|separate|triangulate|poke|spin|delete, ...}; \
object {action: delete|duplicate|rename|visible|set|apply_transform|join|shade|activate, id}; \
modifier {action: add|remove|move|toggle|set|apply, ...}; material {action: add|set|assign|remove, ...}; uv {...}; \
file {action: new|open|save|import|export, path, up: y|z, scale}; texture {index, path}. \
A wrong argument is answered with what the command expected.",
            schema: json!({ "type": "object", "properties": { "command": { "type": "string", "description": "The command name, such as add or transform." }, "arguments": { "type": "object", "description": "The command's arguments." } }, "required": ["command"] }),
        },
        ToolDef {
            name: "notes_list",
            description: "List the notes in the vault with their titles, tags and links.",
            schema: json!({ "type": "object", "properties": {} }),
        },
        ToolDef {
            name: "notes_read",
            description: "Read a note.",
            schema: json!({ "type": "object", "properties": { "path": path }, "required": ["path"] }),
        },
        ToolDef {
            name: "notes_write",
            description: "Create a note or replace its text (Markdown; [[links]] and #tags are understood).",
            schema: json!({ "type": "object", "properties": { "path": path, "text": string }, "required": ["path", "text"] }),
        },
        ToolDef {
            name: "notes_search",
            description: "Search the notes; the best matches come back with a snippet.",
            schema: json!({ "type": "object", "properties": { "query": string, "limit": { "type": "integer", "minimum": 1, "maximum": 50 } }, "required": ["query"] }),
        },
        ToolDef {
            name: "notes_context",
            description: "Gather what the notes say about a question, as text to read before answering it.",
            schema: json!({ "type": "object", "properties": { "question": string }, "required": ["question"] }),
        },
        ToolDef {
            name: "pdf_info",
            description: "A PDF's title, page count and page sizes.",
            schema: json!({ "type": "object", "properties": { "path": path }, "required": ["path"] }),
        },
        ToolDef {
            name: "pdf_text",
            description: "The text of a PDF, page by page.",
            schema: json!({ "type": "object", "properties": { "path": path, "first": { "type": "integer", "minimum": 1, "description": "The first page to return; 1 when left out." } }, "required": ["path"] }),
        },
        ToolDef {
            name: "board_outline",
            description: "Read a whiteboard: its items with their ids, the arrows between them and the plan they spell.",
            schema: json!({ "type": "object", "properties": { "path": path }, "required": ["path"] }),
        },
        ToolDef {
            name: "board_edit",
            description: "Edit a whiteboard (made new when the file is missing) and save it. Each op is one of: \
{op: add, kind and its fields, x, y, w, h, color}; {op: move, id, x, y}; {op: resize, id, w, h}; {op: text, id, text}; {op: color, id, color}; \
{op: check, id, index, done}; {op: connect, from, to, label}; {op: delete, id}; {op: background, background}; \
{op: plan, title, steps: [..]}; {op: kanban, title, columns: [..]}. A wrong op is answered with what was expected.",
            schema: json!({ "type": "object", "properties": { "path": path, "ops": { "type": "array", "items": { "type": "object" } } }, "required": ["path", "ops"] }),
        },
    ];
    schema
}

pub fn call(
    session: &mut Session,
    tool: &str,
    arguments: &Value,
    folder: &Path,
    resolve: &dyn Fn(&str) -> Result<PathBuf, String>,
) -> Result<Reply, String> {
    let file = |name: &str| resolve(text(arguments, name)?);
    let vault = || Vault::open(folder).map_err(fail);
    let reply = match tool {
        "scene" => {
            let mut call = arguments.get("arguments").cloned().unwrap_or(Value::Null);
            if let Some(path) = call.get("path").and_then(Value::as_str) {
                call["path"] = Value::from(resolve(path)?.display().to_string());
            }
            let reply = session.call(text(arguments, "command")?, call).map_err(fail)?;
            // The reply is a length, a JSON header of that length, then geometry the model has no use for.
            let length = reply
                .get(..4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
                .ok_or("the editor's reply is too short")?;
            let header: Value =
                serde_json::from_slice(reply.get(4..4 + length).ok_or("the editor's reply is cut off")?)
                    .map_err(fail)?;
            header["meta"].to_string()
        }
        "notes_list" => serde_json::to_string(&vault()?.list().map_err(fail)?).map_err(fail)?,
        // The vault checks note paths itself, so they are handed over as they came.
        "notes_read" => vault()?.read(text(arguments, "path")?).map_err(fail)?,
        "notes_write" => {
            vault()?.write(text(arguments, "path")?, text(arguments, "text")?).map_err(fail)?;
            "saved".to_string()
        }
        "notes_search" => {
            let limit = arguments.get("limit").and_then(Value::as_u64).unwrap_or(10).clamp(1, 50) as usize;
            serde_json::to_string(&vault()?.search(text(arguments, "query")?, limit).map_err(fail)?).map_err(fail)?
        }
        "notes_context" => vault()?.context_for(text(arguments, "question")?, REPLY / 2).map_err(fail)?,
        "pdf_info" => serde_json::to_string(&office::pdf_info(file("path")?.display().to_string())?).map_err(fail)?,
        "pdf_text" => {
            let pages = office::pdf_text(file("path")?.display().to_string())?;
            let first = arguments.get("first").and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
            let mut out = format!("{} pages\n", pages.len());
            for (index, page) in pages.iter().enumerate().skip(first - 1) {
                let _ = write!(out, "\n--- page {} ---\n{page}\n", index + 1);
                if out.len() > REPLY {
                    break;
                }
            }
            out
        }
        "board_outline" => {
            let board = Board::load(&file("path")?).map_err(fail)?;
            format!("{}\n\n{}", board.outline(), board.plan_text())
        }
        _ => {
            let path = file("path")?;
            let ops: Vec<whiteboard::Op> =
                serde_json::from_value(arguments.get("ops").cloned().unwrap_or(Value::Null)).map_err(fail)?;
            let mut board = if path.exists() {
                Board::load(&path).map_err(fail)?
            } else {
                Board::new(path.file_stem().and_then(|s| s.to_str()).unwrap_or("Board"))
            };
            let made = board.apply(&ops).map_err(fail)?;
            board.save(&path).map_err(fail)?;
            format!("saved; new ids: {}\n\n{}", made.join(", "), board.outline())
        }
    };
    Ok(Reply::Text(capped(reply, REPLY)))
}
