//! The session log: an append-only, encrypted record of each turn's events (messages, tools, models), searchable and
//! carried along when a chat forks.

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PURPOSE: &str = "chat-event";
pub const MAX_EVENTS: u64 = 50_000;
pub const MAX_RECORD_BYTES: usize = 256 * 1024;
pub const MAX_TEXT_CHARS: usize = 4_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    UserMessage,
    SystemPrompt,
    MemoryRecalled,
    Compacted,
    ModelReply,
    ToolRequest,
    ToolResult,
    Approval,
    Error,
    ModelRouted,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::UserMessage => "user message",
            Self::SystemPrompt => "system prompt",
            Self::MemoryRecalled => "memory",
            Self::Compacted => "compaction",
            Self::ModelReply => "model reply",
            Self::ToolRequest => "tool request",
            Self::ToolResult => "tool result",
            Self::Approval => "approval",
            Self::Error => "error",
            Self::ModelRouted => "model routing",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    #[serde(default)]
    pub seq: u64,
    pub at: DateTime<Utc>,
    pub kind: Kind,
    pub source: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

impl Event {
    pub fn new(kind: Kind, source: impl Into<String>, text: impl Into<String>) -> Self {
        let text: String = text.into();
        let clipped = if text.chars().count() > MAX_TEXT_CHARS {
            let mut short: String = text.chars().take(MAX_TEXT_CHARS).collect();
            short.push('…');
            short
        } else {
            text.clone()
        };
        Self {
            seq: 0,
            at: Utc::now(),
            kind,
            source: source.into(),
            text: clipped,
            turn: None,
            model: None,
            bytes: Some(text.len() as u64),
        }
    }

    pub fn in_turn(mut self, turn: &str) -> Self {
        self.turn = Some(turn.to_string());
        self
    }

    pub fn by_model(mut self, model: &str) -> Self {
        self.model = Some(model.to_string());
        self
    }
}

static LOCK: Mutex<()> = Mutex::new(());

fn directory(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("events")
}

fn log_path(workspace: &Path, session_id: &str) -> PathBuf {
    directory(workspace).join(format!("{session_id}.log"))
}

pub fn append(workspace: &Path, session_id: &str, event: Event) -> Result<u64> {
    super::validate_id(session_id)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let existing = read_locked(workspace, session_id, 0, usize::MAX)?;
    ensure!((existing.len() as u64) < MAX_EVENTS, "this conversation already holds {MAX_EVENTS} log records");
    let mut event = event;
    event.seq = existing.last().map(|e| e.seq + 1).unwrap_or(0);
    log(workspace, session_id).append(&event)?;
    Ok(event.seq)
}

fn log<'a>(workspace: &'a Path, session_id: &'a str) -> crate::vault::log::Log<'a> {
    crate::vault::log::Log {
        workspace,
        path: log_path(workspace, session_id),
        purpose: PURPOSE,
        id: session_id,
        max_record: MAX_RECORD_BYTES,
        max_file: MAX_EVENTS * MAX_RECORD_BYTES as u64,
    }
}

fn read_locked(workspace: &Path, session_id: &str, from: u64, limit: usize) -> Result<Vec<Event>> {
    log(workspace, session_id).read(|event: &Event| event.seq >= from, limit)
}

pub fn read(workspace: &Path, session_id: &str, from: u64, limit: usize) -> Result<Vec<Event>> {
    super::validate_id(session_id)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    read_locked(workspace, session_id, from, limit.max(1))
}

pub fn count(workspace: &Path, session_id: &str) -> usize {
    read(workspace, session_id, 0, usize::MAX).map(|events| events.len()).unwrap_or(0)
}

pub fn delete(workspace: &Path, session_id: &str) -> Result<()> {
    super::validate_id(session_id)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = log_path(workspace, session_id);
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub fn copy(workspace: &Path, from_session: &str, to_session: &str) -> Result<usize> {
    let events = read(workspace, from_session, 0, usize::MAX)?;
    for event in &events {
        append(workspace, to_session, Event { seq: 0, ..event.clone() })?;
    }
    Ok(events.len())
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub session_id: String,
    pub title: String,
    pub kind: String,
    pub snippet: String,
    pub at: DateTime<Utc>,
}

fn snippet(text: &str, needle: &str) -> String {
    let lower = text.to_lowercase();
    let at = lower.find(&needle.to_lowercase()).unwrap_or(0);
    let start = text[..at].char_indices().rev().nth(40).map(|(i, _)| i).unwrap_or(0);
    let end = text[at..].char_indices().nth(120).map(|(i, _)| at + i).unwrap_or(text.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.push_str(text[start..end].trim());
    if end < text.len() {
        out.push('…');
    }
    out.replace('\n', " ")
}

pub fn search(workspace: &Path, query: &str, limit: usize) -> Result<Vec<Hit>> {
    let needle = query.trim().to_lowercase();
    ensure!(needle.chars().count() >= 2, "search for at least two characters");
    let mut hits = Vec::new();
    for summary in super::list(workspace).context("the conversation index could not be read")? {
        let session = match super::load(workspace, &summary.id) {
            Ok(session) => session,
            Err(_) => continue,
        };
        for message in &session.messages {
            if message.content.to_lowercase().contains(&needle) {
                hits.push(Hit {
                    session_id: summary.id.clone(),
                    title: summary.title.clone(),
                    kind: message.role.clone(),
                    snippet: snippet(&message.content, &needle),
                    at: message.timestamp,
                });
                break;
            }
        }
        if hits.iter().any(|hit| hit.session_id == summary.id) {
            continue;
        }
        for event in read(workspace, &summary.id, 0, usize::MAX).unwrap_or_default() {
            if event.text.to_lowercase().contains(&needle) {
                hits.push(Hit {
                    session_id: summary.id.clone(),
                    title: summary.title.clone(),
                    kind: event.kind.label().to_string(),
                    snippet: snippet(&event.text, &needle),
                    at: event.at,
                });
                break;
            }
        }
        if hits.len() >= limit {
            break;
        }
    }
    Ok(hits)
}
