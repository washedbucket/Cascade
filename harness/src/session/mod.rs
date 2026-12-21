//! Chats: messages, attachments sealed on disk, pins and chapters, titles, forks, archiving, rewinding with restore
//! points, and safe concurrent updates.

pub mod events;

use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Utc};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const CHAT_EXTENSION: &str = "chat";
const LEGACY_EXTENSION: &str = "json";
const CHAT_PURPOSE: &str = "chat";
const INDEX_PURPOSE: &str = "chat-index";
const INDEX_ID: &str = "sessions";
const MAX_LEGACY_BYTES: u64 = 256 << 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
}

const BLOB_PURPOSE: &str = "chat-attachment";

fn blob_dir(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("attachments")
}

pub fn save_blob(workspace: &Path, bytes: &[u8]) -> Result<String> {
    use extras::sha2::Digest;
    let id: String = extras::sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    let path = blob_dir(workspace).join(&id);
    if !path.exists() {
        fs::create_dir_all(blob_dir(workspace))?;
        let key = crate::vault::master_key(workspace)?;
        let sealed = crate::vault::seal(&key, BLOB_PURPOSE, &id, bytes)?;
        crate::config::write_atomic(&path, &sealed)?;
    }
    Ok(id)
}

pub fn load_blob(workspace: &Path, id: &str) -> Result<extras::zeroize::Zeroizing<Vec<u8>>> {
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("invalid attachment id");
    }
    let key = crate::vault::master_key(workspace)?;
    let sealed = crate::vault::read_bounded(&blob_dir(workspace).join(id), crate::vault::MAX_SEALED_BYTES)?;
    crate::vault::open(&key, BLOB_PURPOSE, id, &sealed).context("attachment could not be decrypted")
}

pub fn expanded_content(message: &Message) -> String {
    let mut out = message.content.clone();
    for file in &message.files {
        match (&file.text, &file.blob) {
            (Some(text), _) => {
                out.push_str(&format!("\n\n<file name=\"{}\">\n{}\n</file>", file.name.replace('"', "'"), text));
            }
            (None, Some(_)) => out.push_str(&format!("\n\n[attached image: {}]", file.name.replace(['[', ']'], ""))),
            _ => {}
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub content: String,
    pub timestamp: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restore_points: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used: Vec<String>,
    /// A pin on this message: a chapter in the chat's outline, or a note kept at the top of the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<Pin>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinKind {
    /// Starts a named chapter; the chapters list jumps between them.
    Chapter,
    /// Stays in view at the top of the chat.
    Chat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub kind: PinKind,
    pub title: String,
}

impl Message {
    pub fn new(role: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
            timestamp: Utc::now(),
            model: None,
            files: Vec::new(),
            thought_seconds: None,
            thinking: None,
            restore_points: Vec::new(),
            used: Vec::new(),
            pin: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Rewound {
    pub session: Session,
    pub prompt: String,
    pub files: Vec<Attachment>,
    pub restored: Vec<String>,
    pub undo_points: Vec<String>,
    pub removed_messages: usize,
}

pub fn rewind(workspace: &Path, id: &str, index: usize, restore_files: bool) -> Result<Rewound> {
    let current = load(workspace, id)?;
    ensure!(index < current.messages.len(), "there is no message at position {index}");
    ensure!(
        matches!(current.messages[index].role.as_str(), "user" | "you"),
        "rewinding goes back to one of your messages"
    );
    let removed: Vec<Message> = current.messages[index..].to_vec();
    let mut restored = Vec::new();
    let mut undo_points = Vec::new();
    if restore_files {
        let points: Vec<String> = removed.iter().flat_map(|m| m.restore_points.iter().cloned()).collect();
        for point in points.iter().rev() {
            match crate::security::restore::restore(workspace, point) {
                Ok(done) => {
                    restored.extend(done.rewritten);
                    restored.extend(done.removed);
                    undo_points.push(done.undo_point);
                }
                Err(error) => anyhow::bail!("files could not be restored to that point: {error:#}"),
            }
        }
        restored.sort();
        restored.dedup();
    }
    let undo_point = undo_points.first().cloned();
    let session = update(workspace, id, |s| {
        s.redo = Some(Redo { at: index, messages: removed.clone(), point: undo_point });
        s.messages.truncate(index);
    })?;
    let _ = events::append(
        workspace,
        id,
        events::Event::new(
            events::Kind::UserMessage,
            "rewind",
            format!("rewound to message {index}; removed {} messages", removed.len()),
        ),
    );
    Ok(Rewound {
        session,
        prompt: removed[0].content.clone(),
        files: removed[0].files.clone(),
        restored,
        undo_points,
        removed_messages: removed.len(),
    })
}

/// Brings back what the last rewind removed: its messages, and the files as they were before it when `restore_files`.
/// Only while no new message has been added since the rewind (`at` is the message count the rewind left).
pub fn redo(workspace: &Path, id: &str, restore_files: bool) -> Result<Session> {
    let current = load(workspace, id)?;
    let Some(redo) = current.redo.clone() else { bail!("there is nothing to redo") };
    ensure!(current.messages.len() == redo.at, "a message was sent after the rewind, so there is nothing to redo");
    if restore_files && let Some(point) = &redo.point {
        crate::security::restore::restore(workspace, point)
            .map_err(|error| anyhow::anyhow!("files could not be restored: {error:#}"))?;
    }
    let session = update(workspace, id, |s| {
        s.messages.extend(redo.messages);
        s.redo = None;
    })?;
    let _ = events::append(
        workspace,
        id,
        events::Event::new(
            events::Kind::UserMessage,
            "redo",
            format!("redid the rewind; {} messages back", session.messages.len() - current.messages.len()),
        ),
    );
    Ok(session)
}
pub fn attach_restore_point(workspace: &Path, id: &str, point: &str) -> Result<()> {
    update(workspace, id, |s| {
        if let Some(last) =
            s.messages.iter_mut().rev().find(|m| matches!(m.role.as_str(), "assistant" | "cascade" | "user" | "you"))
            && !last.restore_points.iter().any(|p| p == point)
        {
            last.restore_points.push(point.to_string());
        }
    })?;
    Ok(())
}

/// What the last rewind removed, kept so `redo` can bring it back.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Redo {
    pub at: usize,
    pub messages: Vec<Message>,
    /// The restore point taken before the files were rewound, for `redo` to return them.
    pub point: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redo: Option<Redo>,
    pub id: String,
    pub title: String,
    pub model: Option<String>,
    pub mode: String,
    pub messages: Vec<Message>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_from: Option<String>,
    /// The project this chat belongs to (`crate::projects`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// A temporary chat: kept out of the chat list and of memory, and deleted when it is left or Cascade starts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub temporary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SessionIndexEntry {
    id: String,
    title: String,
    model: Option<String>,
    mode: String,
    updated_at: DateTime<Utc>,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    project: Option<String>,
    #[serde(default)]
    temporary: bool,
}

#[derive(Subcommand, Debug)]
pub enum SessionCommand {
    List,
    New,
    Resume {
        id: String,
    },
    /// Go back to one of your messages (its position in the chat); `--files` also restores the files of later changes.
    #[doc = " Go back to one of your messages (its position in the chat); `--files` also restores the files of later changes."]
    Rewind {
        id: String,
        index: usize,
        #[arg(long)]
        files: bool,
    },
    /// Bring back what the last rewind removed; `--files` also returns the files it rewound.
    #[doc = " Bring back what the last rewind removed; `--files` also returns the files it rewound."]
    Redo {
        id: String,
        #[arg(long)]
        files: bool,
    },
    /// Give a chat a new title.
    #[doc = " Give a chat a new title."]
    Rename {
        id: String,
        title: String,
    },
    /// Write a chat as Markdown (default: .cascade/exports/<id>.md).
    #[doc = " Write a chat as Markdown (default: .cascade/exports/<id>.md)."]
    Export {
        id: String,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Remove the messages of a chat, keeping the chat.
    #[doc = " Remove the messages of a chat, keeping the chat."]
    Clear {
        id: String,
    },
}

pub fn dir(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("sessions")
}

fn chat_path(workspace: &Path, id: &str) -> PathBuf {
    dir(workspace).join(format!("{id}.{CHAT_EXTENSION}"))
}

fn legacy_path(workspace: &Path, id: &str) -> PathBuf {
    dir(workspace).join(format!("{id}.{LEGACY_EXTENSION}"))
}

fn index_path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("sessions.index.vault")
}

fn legacy_index_path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("sessions.index.json")
}

/// A new random identifier: 32 hex digits from 16 bytes of the operating system's random source, laid out like a
/// version 4 UUID without hyphens (the form chats have always used), so no UUID crate is needed for it.
pub fn new_id() -> String {
    let mut bytes = [0u8; 16];
    extras::random::fill(&mut bytes)
        .expect("the operating system gave no random bytes; an all-zero identifier would be guessable");
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn validate_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        bail!("invalid session id");
    }
    Ok(())
}

static STORE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn save(workspace: &Path, session: &Session) -> Result<()> {
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    save_locked(workspace, session)
}

pub fn update<F: FnOnce(&mut Session)>(workspace: &Path, id: &str, change: F) -> Result<Session> {
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut session = load_locked(workspace, id)?;
    change(&mut session);
    session.updated_at = Utc::now();
    save_locked(workspace, &session)?;
    Ok(session)
}

fn write_chat(workspace: &Path, session: &Session) -> Result<()> {
    validate_id(&session.id)?;
    let key = crate::vault::master_key(workspace)?;
    let plaintext = extras::zeroize::Zeroizing::new(serde_json::to_vec(session)?);
    let sealed = crate::vault::seal(&key, CHAT_PURPOSE, &session.id, &plaintext)?;
    crate::config::write_kept(&chat_path(workspace, &session.id), &sealed)
}

fn read_chat(workspace: &Path, id: &str) -> Result<Session> {
    let key = crate::vault::master_key(workspace)?;
    crate::config::read_kept(&chat_path(workspace, id), |path| {
        let sealed = crate::vault::read_bounded(path, crate::vault::MAX_SEALED_BYTES)?;
        let plaintext = crate::vault::open(&key, CHAT_PURPOSE, id, &sealed)
            .with_context(|| format!("chat {id} could not be decrypted"))?;
        serde_json::from_slice(&plaintext).with_context(|| format!("chat {id} decrypted to an invalid record"))
    })
}

fn save_locked(workspace: &Path, session: &Session) -> Result<()> {
    write_chat(workspace, session)?;
    let legacy = legacy_path(workspace, &session.id);
    if legacy.exists() {
        fs::remove_file(legacy)?;
    }
    update_index(workspace, session)
}

fn migrate_legacy(workspace: &Path, id: &str) -> Result<Session> {
    let legacy = legacy_path(workspace, id);
    let raw = extras::zeroize::Zeroizing::new(crate::vault::read_bounded(&legacy, MAX_LEGACY_BYTES)?);
    let session: Session = serde_json::from_slice(&raw)
        .with_context(|| format!("legacy chat {id} is not a valid record; it was left untouched"))?;
    if session.id != id {
        bail!("legacy chat file {id} names a different session id; it was left untouched");
    }
    write_chat(workspace, &session)?;
    let verified = read_chat(workspace, id)?;
    if serde_json::to_vec(&verified)? != serde_json::to_vec(&session)? {
        bail!("encrypted copy of chat {id} did not read back identically; the plaintext file was kept");
    }
    fs::remove_file(&legacy)?;
    Ok(session)
}

fn load_locked(workspace: &Path, id: &str) -> Result<Session> {
    validate_id(id)?;
    if chat_path(workspace, id).exists() {
        let session = read_chat(workspace, id)?;
        let legacy = legacy_path(workspace, id);
        if legacy.exists() {
            fs::remove_file(legacy)?;
        }
        return Ok(session);
    }
    if legacy_path(workspace, id).exists() {
        return migrate_legacy(workspace, id);
    }
    bail!("session not found: {id}")
}

pub fn load(workspace: &Path, id: &str) -> Result<Session> {
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_locked(workspace, id)
}

fn list_every(workspace: &Path) -> Result<Vec<SessionSummary>> {
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if index_path(workspace).exists() && !legacy_index_path(workspace).exists() {
        return Ok(read_index(workspace)?.into_iter().map(SessionSummary::from).collect());
    }
    rebuild_index(workspace)
}

pub fn list(workspace: &Path) -> Result<Vec<SessionSummary>> {
    Ok(list_every(workspace)?.into_iter().filter(|s| !s.archived && !s.temporary).collect())
}

/// Deletes every temporary chat; Cascade does this when it starts, since a temporary chat ends with the window.
pub fn purge_temporary(workspace: &Path) -> Result<usize> {
    let gone: Vec<String> = list_every(workspace)?.into_iter().filter(|s| s.temporary).map(|s| s.id).collect();
    for id in &gone {
        delete(workspace, id)?;
    }
    Ok(gone.len())
}

/// Pins the message at `index` as a chapter or to the top of the chat, or unpins it with `None`.
pub fn pin_message(workspace: &Path, id: &str, index: usize, pin: Option<Pin>) -> Result<Session> {
    let pin = pin.map(|p| Pin {
        kind: p.kind,
        title: p.title.chars().filter(|c| !c.is_control()).take(120).collect::<String>().trim().to_string(),
    });
    update(workspace, id, |session| {
        if let Some(message) = session.messages.get_mut(index) {
            message.pin = pin.clone();
        }
    })
}

pub fn list_archived(workspace: &Path) -> Result<Vec<SessionSummary>> {
    Ok(list_every(workspace)?.into_iter().filter(|s| s.archived).collect())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    pub model: Option<String>,
    pub mode: String,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub temporary: bool,
}

impl From<&Session> for SessionSummary {
    fn from(x: &Session) -> Self {
        Self {
            id: x.id.clone(),
            title: x.title.clone(),
            model: x.model.clone(),
            mode: x.mode.clone(),
            updated_at: x.updated_at,
            pinned: x.pinned,
            archived: x.archived,
            project: x.project.clone(),
            temporary: x.temporary,
        }
    }
}

impl From<SessionIndexEntry> for SessionSummary {
    fn from(x: SessionIndexEntry) -> Self {
        Self {
            id: x.id,
            title: x.title,
            model: x.model,
            mode: x.mode,
            updated_at: x.updated_at,
            pinned: x.pinned,
            archived: x.archived,
            project: x.project,
            temporary: x.temporary,
        }
    }
}

impl From<&Session> for SessionIndexEntry {
    fn from(x: &Session) -> Self {
        Self {
            id: x.id.clone(),
            title: x.title.clone(),
            model: x.model.clone(),
            mode: x.mode.clone(),
            updated_at: x.updated_at,
            pinned: x.pinned,
            archived: x.archived,
            project: x.project.clone(),
            temporary: x.temporary,
        }
    }
}

fn read_index(workspace: &Path) -> Result<Vec<SessionIndexEntry>> {
    let path = index_path(workspace);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let key = crate::vault::master_key(workspace)?;
    crate::config::read_kept(&path, |path| {
        let sealed = crate::vault::read_bounded(path, crate::vault::MAX_SEALED_BYTES)?;
        let plaintext =
            crate::vault::open(&key, INDEX_PURPOSE, INDEX_ID, &sealed).context("chat index could not be decrypted")?;
        Ok(serde_json::from_slice(&plaintext)?)
    })
}

fn write_index(workspace: &Path, entries: &[SessionIndexEntry]) -> Result<()> {
    let key = crate::vault::master_key(workspace)?;
    let plaintext = extras::zeroize::Zeroizing::new(serde_json::to_vec(entries)?);
    let sealed = crate::vault::seal(&key, INDEX_PURPOSE, INDEX_ID, &plaintext)?;
    crate::config::write_kept(&index_path(workspace), &sealed)
}

fn update_index(workspace: &Path, session: &Session) -> Result<()> {
    if !index_path(workspace).exists() || legacy_index_path(workspace).exists() {
        rebuild_index(workspace)?;
    }
    let mut all = read_index(workspace)?;
    let next = SessionIndexEntry::from(session);
    if let Some(existing) = all.iter_mut().find(|x| x.id == next.id) {
        *existing = next;
    } else {
        all.push(next);
    }
    all.sort_by_key(|x| std::cmp::Reverse(x.updated_at));
    write_index(workspace, &all)
}

fn rebuild_index(workspace: &Path) -> Result<Vec<SessionSummary>> {
    let d = dir(workspace);
    let mut entries = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    if d.exists() {
        let mut ids = Vec::new();
        for e in fs::read_dir(&d)? {
            let p = e?.path();
            let extension = p.extension().and_then(|x| x.to_str());
            if extension != Some(CHAT_EXTENSION) && extension != Some(LEGACY_EXTENSION) {
                continue;
            }
            let Some(id) = p.file_stem().and_then(|x| x.to_str()) else { continue };
            if validate_id(id).is_err() {
                continue;
            }
            ids.push(id.to_string());
        }
        ids.sort();
        ids.dedup();
        for id in ids {
            if let Ok(session) = load_locked(workspace, &id)
                && seen.insert(session.id.clone())
            {
                entries.push(SessionIndexEntry::from(&session));
            }
        }
    }
    entries.sort_by_key(|x| std::cmp::Reverse(x.updated_at));
    write_index(workspace, &entries)?;
    let legacy = legacy_index_path(workspace);
    if legacy.exists() {
        fs::remove_file(legacy)?;
    }
    Ok(entries.into_iter().map(SessionSummary::from).collect())
}

pub async fn handle(workspace: &Path, cmd: SessionCommand) -> Result<()> {
    match cmd {
        SessionCommand::List => {
            for s in list(workspace)? {
                println!("{}\t{}\t{}\t{}", s.id, s.title, s.mode, s.updated_at);
            }
        }
        SessionCommand::New => {
            let s = new("New chat", None, "chat");
            save(workspace, &s)?;
            println!("{}", s.id);
        }
        SessionCommand::Resume { id } => println!("{}", serde_json::to_string_pretty(&load(workspace, &id)?)?),
        SessionCommand::Rewind { id, index, files } => {
            let rewound = rewind(workspace, &id, index, files)?;
            println!(
                "rewound to message {index}; removed {} messages; restored {} files",
                rewound.removed_messages,
                rewound.restored.len()
            );
        }
        SessionCommand::Redo { id, files } => {
            let session = redo(workspace, &id, files)?;
            println!("redone; the chat has {} messages", session.messages.len());
        }
        SessionCommand::Rename { id, title } => println!("renamed to {}", rename(workspace, &id, &title)?.title),
        SessionCommand::Export { id, out } => println!("exported to {}", export(workspace, &id, out)?.display()),
        SessionCommand::Clear { id } => {
            update(workspace, &id, |session| session.messages.clear())?;
            println!("cleared");
        }
    }
    Ok(())
}

pub fn new(title: impl Into<String>, model: Option<String>, mode: impl Into<String>) -> Session {
    let now = Utc::now();
    Session {
        redo: None,
        id: new_id(),
        title: title.into(),
        model,
        mode: mode.into(),
        messages: Vec::new(),
        updated_at: now,
        pinned: false,
        archived: false,
        forked_from: None,
        project: None,
        temporary: false,
    }
}

pub const MAX_TITLE_CHARS: usize = 120;
pub const SUMMARY_ROLE: &str = "summary";

pub fn is_shown(role: &str) -> bool {
    matches!(role, "user" | "you" | "assistant" | "cascade")
}

pub fn shown_position(session: &Session, shown: usize) -> Option<usize> {
    session.messages.iter().enumerate().filter(|(_, m)| is_shown(&m.role)).nth(shown).map(|(i, _)| i)
}

fn with_used(message: &Message) -> Message {
    let mut out = message.clone();
    if !out.used.is_empty() {
        out.content = format!("{}\n\n[Tools run in this turn: {}]", out.content, out.used.join("; "));
    }
    out
}

pub fn context_after_summary(history: &[Message]) -> Vec<Message> {
    match history.iter().rposition(|m| m.role == SUMMARY_ROLE) {
        Some(at) => {
            let mut out = Vec::with_capacity(history.len() - at);
            out.push(Message::new(
                "user",
                format!(
                    "Summary of the earlier part of this conversation:
{}",
                    history[at].content
                ),
            ));
            out.extend(history[at + 1..].iter().filter(|m| is_shown(&m.role)).map(with_used));
            out
        }
        None => history.iter().filter(|m| is_shown(&m.role)).map(with_used).collect(),
    }
}

pub fn transcript(history: &[Message]) -> String {
    history
        .iter()
        .filter(|m| is_shown(&m.role) || m.role == SUMMARY_ROLE)
        .map(|m| {
            let who = if m.role == "assistant" || m.role == "cascade" {
                "assistant"
            } else if m.role == SUMMARY_ROLE {
                "earlier summary"
            } else {
                "user"
            };
            format!("{who}: {}", m.content)
        })
        .collect::<Vec<_>>()
        .join(
            "

",
        )
}

pub fn rename(workspace: &Path, id: &str, title: &str) -> Result<Session> {
    let title = title.trim();
    if title.is_empty() {
        bail!("a conversation title cannot be empty");
    }
    let title: String = title.chars().filter(|c| !c.is_control()).take(MAX_TITLE_CHARS).collect();
    update(workspace, id, |session| session.title = title)
}

pub fn set_pinned(workspace: &Path, id: &str, pinned: bool) -> Result<Session> {
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut session = load_locked(workspace, id)?;
    session.pinned = pinned;
    save_locked(workspace, &session)?;
    Ok(session)
}

pub fn set_archived(workspace: &Path, id: &str, archived: bool) -> Result<Session> {
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut session = load_locked(workspace, id)?;
    session.archived = archived;
    if archived {
        session.pinned = false;
    }
    save_locked(workspace, &session)?;
    Ok(session)
}

fn fork_title(title: &str) -> String {
    let mut out: String = title.chars().take(MAX_TITLE_CHARS.saturating_sub(7)).collect();
    out.push_str(" (fork)");
    out
}

pub fn fork_from(workspace: &Path, id: &str, index: usize) -> Result<Session> {
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let source = load_locked(workspace, id)?;
    ensure!(index < source.messages.len(), "there is no message at position {index}");
    let mut copy = source.clone();
    copy.id = new_id();
    copy.messages.truncate(index + 1);
    for message in &mut copy.messages {
        message.restore_points.clear();
    }
    copy.pinned = false;
    copy.archived = false;
    copy.forked_from = Some(source.id.clone());
    copy.title = fork_title(&source.title);
    copy.updated_at = Utc::now();
    save_locked(workspace, &copy)?;
    let _ = events::append(
        workspace,
        &copy.id,
        events::Event::new(events::Kind::UserMessage, "fork", format!("forked from {} at message {index}", source.id)),
    );
    copy_attributes(workspace, &source.id, &copy.id);
    Ok(copy)
}

pub fn fork(workspace: &Path, id: &str, mode: Option<&str>) -> Result<Session> {
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let source = load_locked(workspace, id)?;
    let mut copy = source.clone();
    copy.id = new_id();
    copy.pinned = false;
    copy.archived = false;
    copy.forked_from = Some(source.id.clone());
    copy.updated_at = Utc::now();
    match mode {
        Some(mode) if mode != source.mode => copy.mode = mode.to_string(),
        _ => copy.title = fork_title(&source.title),
    }
    save_locked(workspace, &copy)?;
    let _ = events::copy(workspace, id, &copy.id);
    copy_attributes(workspace, id, &copy.id);
    Ok(copy)
}

fn copy_attributes(workspace: &Path, from: &str, to: &str) {
    let _ = crate::study::copy(workspace, from, to);
    let _ = crate::meshes::copy(workspace, from, to);
    let _ = crate::gallery::copy(workspace, from, to);
    let _ = crate::artifacts::copy_chat(workspace, from, to);
}

pub fn delete(workspace: &Path, id: &str) -> Result<()> {
    validate_id(id)?;
    let _ = crate::study::delete(workspace, id);
    let _ = crate::meshes::delete(workspace, id);
    let _ = crate::gallery::delete(workspace, id);
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(session) = load_locked(workspace, id)
        && !session.temporary
        && crate::features::enabled(workspace, "privacy.scrapbox_ideas")
    {
        crate::scrapbox::keep_ideas(workspace, &session)?;
    }
    let mut found = false;
    for path in [chat_path(workspace, id), legacy_path(workspace, id)] {
        if path.exists() {
            fs::remove_file(path)?;
            found = true;
        }
    }
    let _ = fs::remove_file(crate::config::previous_path(&chat_path(workspace, id)));
    if !index_path(workspace).exists() || legacy_index_path(workspace).exists() {
        rebuild_index(workspace)?;
    }
    let mut all = read_index(workspace)?;
    let before = all.len();
    all.retain(|x| x.id != id);
    if !found && all.len() == before {
        bail!("session not found: {id}");
    }
    write_index(workspace, &all)?;
    let _ = fs::remove_file(crate::config::previous_path(&index_path(workspace)));
    let _ = crate::memory::forget_conversation(workspace, id);
    let _ = events::delete(workspace, id);
    Ok(())
}

pub fn delete_all(workspace: &Path) -> Result<usize> {
    let ids: Vec<String> = list_every(workspace)?.into_iter().map(|x| x.id).collect();
    for id in &ids {
        delete(workspace, id)?;
    }
    Ok(ids.len())
}

pub fn export_all(workspace: &Path) -> Result<Vec<Session>> {
    let ids: Vec<String> = list_every(workspace)?.into_iter().map(|x| x.id).collect();
    ids.iter().map(|id| load(workspace, id)).collect()
}

pub fn retitle_if_default(session: &mut Session) {
    if session.title != "New chat" && session.title != "Chat" {
        return;
    }
    let Some(first) = session.messages.iter().find(|m| m.role == "user" || m.role == "you") else { return };
    let Some(line) = first.content.lines().map(str::trim).find(|l| !l.is_empty()) else { return };
    let mut title: String = line.chars().take(48).collect();
    if line.chars().count() > 48 {
        title.push('…');
    }
    session.title = title;
}

/// Writes a chat as Markdown to `out`, by default `.cascade/exports/<id>.md`, and returns the path.
pub fn export(workspace: &Path, id: &str, out: Option<PathBuf>) -> Result<PathBuf> {
    // Current limit: export is a local Markdown file, not a shared link; add a share target when one is wanted.
    //
    // A reply keeps the list of tools that ran while it was made (`used`, at most 20 short lines). The screen does not show it; `context_after_summary` adds it to that reply in the text the model reads, so a later question about what was done can be answered.
    let session = load(workspace, id)?;
    let path = out.unwrap_or_else(|| workspace.join(".cascade").join("exports").join(format!("{id}.md")));
    if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(folder)?;
    }
    crate::config::write_atomic(&path, markdown(&session).as_bytes())?;
    Ok(path)
}

pub fn markdown(session: &Session) -> String {
    let mut out = format!("# {}\n", session.title);
    for message in session.messages.iter().filter(|m| is_shown(&m.role)) {
        let who = if matches!(message.role.as_str(), "assistant" | "cascade") {
            message.model.as_deref().unwrap_or("Assistant")
        } else {
            "You"
        };
        out.push_str(&format!("\n## {who}\n\n{}\n", message.content.trim_end()));
        for file in &message.files {
            out.push_str(&format!("\n_Attached: {}_\n", file.name));
        }
    }
    out
}

pub fn append(session: &mut Session, role: impl Into<String>, content: impl Into<String>) {
    session.messages.push(Message::new(role, content));
    session.updated_at = Utc::now();
}
