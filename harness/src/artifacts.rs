//! Artifacts: pages, documents, code and pictures the assistant makes in a chat, sealed on disk with up to a set number
//! of versions each, and shown in viewers with a strict content security policy.

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PURPOSE: &str = "artifact";
pub const MAX_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_VERSIONS: usize = 50;
pub const VIEWER_CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; media-src data: blob:; font-src data:; connect-src 'none'; form-action 'none'; base-uri 'none'; frame-ancestors 'self'";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Html,
    Markdown,
    Code,
    Svg,
    Mermaid,
    Json,
    Csv,
    Text,
}

impl Kind {
    pub fn media_type(self) -> &'static str {
        match self {
            Self::Html => "text/html",
            Self::Markdown => "text/markdown",
            Self::Svg => "image/svg+xml",
            Self::Json => "application/json",
            Self::Csv => "text/csv",
            Self::Code | Self::Mermaid | Self::Text => "text/plain",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Version {
    pub number: u32,
    pub at: DateTime<Utc>,
    pub bytes: usize,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Artifact {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub chat: Option<String>,
    pub created: DateTime<Utc>,
    pub updated: DateTime<Utc>,
    pub current: u32,
    pub versions: Vec<Version>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn root(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("artifacts")
}

fn valid_id(id: &str) -> Result<()> {
    ensure!(id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()), "invalid artifact id");
    Ok(())
}

fn write_sealed(workspace: &Path, path: &Path, id: &str, bytes: &[u8]) -> Result<()> {
    let key = crate::vault::master_key(workspace)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::config::write_atomic(path, &crate::vault::seal(&key, PURPOSE, id, bytes)?)
}

fn read_sealed(workspace: &Path, path: &Path, id: &str) -> Result<Vec<u8>> {
    let key = crate::vault::master_key(workspace)?;
    Ok(crate::vault::open(&key, PURPOSE, id, &crate::vault::read_bounded(path, MAX_BYTES as u64 + 4096)?)?.to_vec())
}

fn meta_path(workspace: &Path, id: &str) -> PathBuf {
    root(workspace).join(id).join("meta")
}

fn version_path(workspace: &Path, id: &str, number: u32) -> PathBuf {
    root(workspace).join(id).join(format!("v{number}"))
}

fn save_meta(workspace: &Path, artifact: &Artifact) -> Result<()> {
    write_sealed(workspace, &meta_path(workspace, &artifact.id), &artifact.id, &serde_json::to_vec(artifact)?)
}

fn clean_title(title: &str) -> Result<String> {
    let title: String = title.chars().filter(|c| !c.is_control()).take(120).collect::<String>().trim().to_string();
    ensure!(!title.is_empty(), "an artifact needs a title");
    Ok(title)
}

pub fn create(
    workspace: &Path,
    chat: Option<&str>,
    title: &str,
    kind: Kind,
    language: Option<&str>,
    content: &str,
) -> Result<Artifact> {
    ensure!(content.len() <= MAX_BYTES, "an artifact holds at most {MAX_BYTES} bytes");
    if let Some(chat) = chat {
        crate::session::validate_id(chat)?;
    }
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let id: String = crate::vault::random_bytes::<8>()?.iter().map(|b| format!("{b:02x}")).collect();
    let now = Utc::now();
    let artifact = Artifact {
        id: id.clone(),
        title: clean_title(title)?,
        kind,
        language: language.map(|l| {
            l.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '#' | '-')).take(32).collect()
        }),
        chat: chat.map(str::to_string),
        created: now,
        updated: now,
        current: 1,
        versions: vec![Version { number: 1, at: now, bytes: content.len(), note: "created".into() }],
    };
    write_sealed(workspace, &version_path(workspace, &id, 1), &id, content.as_bytes())?;
    save_meta(workspace, &artifact)?;
    Ok(artifact)
}

pub fn get(workspace: &Path, id: &str) -> Result<Artifact> {
    valid_id(id)?;
    let bytes = read_sealed(workspace, &meta_path(workspace, id), id)
        .with_context(|| format!("artifact {id} does not exist"))?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn content(workspace: &Path, id: &str, version: Option<u32>) -> Result<String> {
    let artifact = get(workspace, id)?;
    let number = version.unwrap_or(artifact.current);
    ensure!(artifact.versions.iter().any(|v| v.number == number), "artifact {id} has no version {number}");
    String::from_utf8(read_sealed(workspace, &version_path(workspace, id, number), id)?)
        .context("the artifact is not text")
}

pub fn update(workspace: &Path, id: &str, content: &str, note: &str) -> Result<Artifact> {
    ensure!(content.len() <= MAX_BYTES, "an artifact holds at most {MAX_BYTES} bytes");
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut artifact = get(workspace, id)?;
    let number = artifact.versions.iter().map(|v| v.number).max().unwrap_or(0) + 1;
    write_sealed(workspace, &version_path(workspace, id, number), id, content.as_bytes())?;
    let now = Utc::now();
    artifact.versions.push(Version {
        number,
        at: now,
        bytes: content.len(),
        note: note.chars().filter(|c| !c.is_control()).take(200).collect(),
    });
    artifact.current = number;
    artifact.updated = now;
    while artifact.versions.len() > MAX_VERSIONS {
        let old = artifact.versions.remove(0);
        let _ = std::fs::remove_file(version_path(workspace, id, old.number));
    }
    save_meta(workspace, &artifact)?;
    Ok(artifact)
}

pub fn select_version(workspace: &Path, id: &str, number: u32) -> Result<Artifact> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut artifact = get(workspace, id)?;
    ensure!(artifact.versions.iter().any(|v| v.number == number), "artifact {id} has no version {number}");
    artifact.current = number;
    artifact.updated = Utc::now();
    save_meta(workspace, &artifact)?;
    Ok(artifact)
}

pub fn rename(workspace: &Path, id: &str, title: &str) -> Result<Artifact> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut artifact = get(workspace, id)?;
    artifact.title = clean_title(title)?;
    save_meta(workspace, &artifact)?;
    Ok(artifact)
}

pub fn list(workspace: &Path, chat: Option<&str>) -> Result<Vec<Artifact>> {
    let Ok(entries) = std::fs::read_dir(root(workspace)) else { return Ok(Vec::new()) };
    let mut out: Vec<Artifact> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| get(workspace, &e.file_name().to_string_lossy()).ok())
        .filter(|a| chat.is_none_or(|c| a.chat.as_deref() == Some(c)))
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.updated));
    Ok(out)
}

pub fn delete(workspace: &Path, id: &str) -> Result<()> {
    valid_id(id)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let directory = root(workspace).join(id);
    ensure!(directory.exists(), "artifact {id} does not exist");
    std::fs::remove_dir_all(directory)?;
    Ok(())
}

pub fn copy_chat(workspace: &Path, from: &str, to: &str) -> Result<usize> {
    crate::session::validate_id(to)?;
    let originals = list(workspace, Some(from))?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for original in &originals {
        let id: String = crate::vault::random_bytes::<8>()?.iter().map(|b| format!("{b:02x}")).collect();
        for version in &original.versions {
            let bytes = read_sealed(workspace, &version_path(workspace, &original.id, version.number), &original.id)?;
            write_sealed(workspace, &version_path(workspace, &id, version.number), &id, &bytes)?;
        }
        let copy = Artifact { id, chat: Some(to.to_string()), ..original.clone() };
        save_meta(workspace, &copy)?;
    }
    Ok(originals.len())
}

pub struct Block {
    pub kind: Kind,
    pub language: Option<String>,
    pub title: String,
    pub content: String,
}

fn kind_of(word: &str) -> Option<(Kind, Option<String>)> {
    let (head, language) = match word.split_once(':') {
        Some((h, l)) => (h, Some(l.to_string())),
        None => (word, None),
    };
    let kind = match head.to_ascii_lowercase().as_str() {
        "html" | "app" | "page" | "game" => Kind::Html,
        "markdown" | "md" | "document" | "doc" => Kind::Markdown,
        "code" => Kind::Code,
        "svg" => Kind::Svg,
        "mermaid" | "diagram" => Kind::Mermaid,
        "json" => Kind::Json,
        "csv" | "table" => Kind::Csv,
        "text" | "txt" => Kind::Text,
        _ => return None,
    };
    Some((kind, language))
}

pub fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim_start();
        let fence = line.chars().take_while(|c| *c == '`').count();
        let info = &line[fence..];
        if fence >= 3 && info.starts_with("artifact") {
            let rest = info["artifact".len()..].trim();
            let (word, title) = rest.split_once(' ').unwrap_or((rest, ""));
            let marker = "`".repeat(fence);
            let end = (i + 1..lines.len()).find(|j| lines[*j].trim() == marker);
            let Some(end) = end else { break };
            if let Some((kind, language)) = kind_of(word) {
                let title = title.trim().trim_matches('"').trim();
                let content = lines[i + 1..end].join("\n");
                if !content.trim().is_empty() {
                    out.push(Block {
                        kind,
                        language,
                        title: if title.is_empty() { "Untitled".into() } else { title.chars().take(120).collect() },
                        content,
                    });
                }
            }
            i = end + 1;
            continue;
        }
        i += 1;
    }
    out
}

pub fn absorb(workspace: &Path, chat: &str, text: &str) -> Result<Vec<Artifact>> {
    let found = blocks(text);
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let existing = list(workspace, Some(chat))?;
    let mut saved = Vec::new();
    for block in found.into_iter().take(12) {
        if block.content.len() > MAX_BYTES {
            continue;
        }
        let same = existing.iter().find(|a| a.title.eq_ignore_ascii_case(block.title.trim()) && a.kind == block.kind);
        let artifact = match same {
            Some(a) if content(workspace, &a.id, None).is_ok_and(|c| c == block.content) => continue,
            Some(a) => update(workspace, &a.id, &block.content, "updated in chat")?,
            None => create(workspace, Some(chat), &block.title, block.kind, block.language.as_deref(), &block.content)?,
        };
        saved.push(artifact);
    }
    Ok(saved)
}

pub fn served_csp() -> String {
    VIEWER_CSP.replace(
        "frame-ancestors 'self'",
        "frame-ancestors http://tauri.localhost https://tauri.localhost tauri://localhost",
    )
}

pub fn viewer_document(artifact: &Artifact, content: &str) -> String {
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let csp = format!("<meta http-equiv=\"Content-Security-Policy\" content=\"{VIEWER_CSP}\">");
    match artifact.kind {
        Kind::Html => {
            let lower = content.to_ascii_lowercase();
            match lower.find("<head>") {
                Some(at) => format!("{}<head>{csp}{}", &content[..at], &content[at + 6..]),
                None => format!("<!doctype html><html><head>{csp}</head><body>{content}</body></html>"),
            }
        }
        Kind::Svg => format!(
            "<!doctype html><html><head>{csp}</head><body style=\"margin:0\"><img alt=\"\" src=\"data:image/svg+xml;base64,{}\"></body></html>",
            crate::api::base64(content.as_bytes())
        ),
        _ => format!(
            "<!doctype html><html><head>{csp}<meta charset=utf-8></head><body><pre style=\"white-space:pre-wrap\">{}</pre></body></html>",
            escape(content)
        ),
    }
}

#[cfg(test)]
mod fence_tests {
    use super::*;

    #[test]
    fn finds_artifact_fences_with_nested_code() {
        let text = "Here it is.\n````artifact markdown Setup guide\n# Guide\n```bash\nls\n```\n````\nand\n```artifact html \"Clock\"\n<p>hi</p>\n```\n```artifact nope X\nz\n```";
        let found = blocks(text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].title, "Setup guide");
        assert!(found[0].content.contains("```bash"));
        assert_eq!(found[1].kind, Kind::Html);
        assert_eq!(found[1].title, "Clock");
    }
}
