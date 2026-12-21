//! Viewer windows for artifacts and documents, each in its own window with a strict content security policy.

use cascade_cli::artifacts;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::http::{Request, Response};
use tauri::{AppHandle, UriSchemeResponder};
use tauri_plugin_dialog::DialogExt;

pub const ARTIFACT: &str = "artifact";
pub const DOCUMENT: &str = "document";
const MAX_DOCUMENT: u64 = 256 << 20;
const MAX_OPEN: usize = 64;

static DOCUMENTS: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

fn answer(status: u16, content_type: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("content-type", content_type)
        .header("x-content-type-options", "nosniff")
        .body(body)
        .unwrap_or_default()
}

fn parts(request: &Request<Vec<u8>>) -> Vec<String> {
    request.uri().path().split('/').filter(|p| !p.is_empty()).map(str::to_string).collect()
}

pub fn artifact(webview: &str, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    if webview != "main" {
        responder.respond(answer(404, "text/plain", Vec::new()));
        return;
    }
    let parts = parts(&request);
    let served = (|| -> anyhow::Result<String> {
        let workspace = crate::turns::workspace()?;
        let id = parts.first().ok_or_else(|| anyhow::anyhow!("no artifact"))?;
        let version = parts.get(1).and_then(|v| v.parse::<u32>().ok());
        let artifact = artifacts::get(&workspace, id)?;
        let content = artifacts::content(&workspace, id, version)?;
        Ok(artifacts::viewer_document(&artifact, &content))
    })();
    let response = match served {
        Ok(document) => Response::builder()
            .status(200)
            .header("content-type", "text/html; charset=utf-8")
            .header("content-security-policy", artifacts::served_csp())
            .header("x-content-type-options", "nosniff")
            .header("referrer-policy", "no-referrer")
            .body(document.into_bytes())
            .unwrap_or_default(),
        Err(error) => answer(404, "text/plain; charset=utf-8", format!("{error:#}").into_bytes()),
    };
    responder.respond(response);
}

pub fn document(webview: &str, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    if webview != "main" {
        responder.respond(answer(404, "text/plain", Vec::new()));
        return;
    }
    let token = parts(&request).into_iter().next().unwrap_or_default();
    let path = DOCUMENTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&token).cloned());
    std::thread::spawn(move || {
        let response = match path.map(std::fs::read) {
            Some(Ok(bytes)) => Response::builder()
                .status(200)
                .header("content-type", "application/pdf")
                .header("content-security-policy", "default-src 'none'; frame-ancestors http://tauri.localhost https://tauri.localhost tauri://localhost")
                .header("x-content-type-options", "nosniff")
                .body(bytes)
                .unwrap_or_default(),
            _ => answer(404, "text/plain", Vec::new()),
        };
        responder.respond(response);
    });
}

#[derive(Serialize)]
pub struct Opened {
    token: String,
    name: String,
    bytes: u64,
}

fn register(path: PathBuf) -> Result<Opened, String> {
    let meta = std::fs::metadata(&path).map_err(|e| format!("{} cannot be read: {e}", path.display()))?;
    if !meta.is_file() || meta.len() > MAX_DOCUMENT {
        return Err("choose a PDF file of at most 256 MB".into());
    }
    let mut head = [0u8; 5];
    use std::io::Read;
    std::fs::File::open(&path).and_then(|mut f| f.read_exact(&mut head)).map_err(|e| e.to_string())?;
    if &head != b"%PDF-" {
        return Err("that file is not a PDF".into());
    }
    let mut bytes = [0u8; 12];
    extras::random::fill(&mut bytes).map_err(|e| e.to_string())?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "document.pdf".into());
    let mut open = DOCUMENTS.lock().unwrap_or_else(|e| e.into_inner());
    let map = open.get_or_insert_with(HashMap::new);
    if map.len() >= MAX_OPEN {
        map.clear();
    }
    map.insert(token.clone(), path);
    Ok(Opened { token, name, bytes: meta.len() })
}

fn inside(workspace: &Path, relative: &str) -> Result<PathBuf, String> {
    let candidate = workspace.join(relative);
    let resolved = candidate.canonicalize().map_err(|_| format!("{relative} is not in this workspace"))?;
    let root = workspace.canonicalize().map_err(|e| e.to_string())?;
    if !resolved.starts_with(&root) {
        return Err(format!("{relative} is outside this workspace"));
    }
    Ok(resolved)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn document_open(app: AppHandle, path: Option<String>) -> Result<Option<Opened>, String> {
    match path.filter(|p| !p.trim().is_empty()) {
        Some(relative) => {
            let workspace = crate::turns::workspace().map_err(|e| format!("{e:#}"))?;
            register(inside(&workspace, relative.trim())?).map(Some)
        }
        None => {
            let picker = app.dialog().file().set_title("Open a PDF").add_filter("PDF", &["pdf"]);
            let Some(chosen) = tauri::async_runtime::spawn_blocking(move || picker.blocking_pick_file())
                .await
                .map_err(|e| e.to_string())?
            else {
                return Ok(None);
            };
            register(chosen.into_path().map_err(|e| e.to_string())?).map(Some)
        }
    }
}
