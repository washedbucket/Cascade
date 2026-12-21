//! Search history, sealed on disk, with suggestions of similar searches.

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const MAX_ENTRIES: usize = 5000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub query: String,
    pub category: super::Category,
    pub at: DateTime<Utc>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("se").join("history.log")
}

fn log(workspace: &Path) -> extras::vault::log::Log<'_> {
    extras::vault::log::Log {
        workspace,
        path: path(workspace),
        purpose: "se-history",
        id: "history",
        max_record: 4096,
        max_file: 16 * 1024 * 1024,
    }
}

pub fn record(workspace: &Path, query: &str, category: super::Category) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let entries: Vec<Entry> = log(workspace).read(|_: &Entry| true, usize::MAX).unwrap_or_default();
    if entries.len() >= MAX_ENTRIES {
        rewrite(workspace, &entries[entries.len() - MAX_ENTRIES / 2..])?;
    }
    log(workspace).append(&Entry {
        query: query.chars().take(super::MAX_QUERY_CHARS).collect(),
        category,
        at: Utc::now(),
    })
}

fn rewrite(workspace: &Path, keep: &[Entry]) -> Result<()> {
    let file = path(workspace);
    if keep.is_empty() {
        if file.exists() {
            std::fs::remove_file(&file)?;
        }
        return Ok(());
    }
    let temporary = file.with_extension("log.new");
    let _ = std::fs::remove_file(&temporary);
    let staged = extras::vault::log::Log { path: temporary.clone(), ..log(workspace) };
    for entry in keep {
        staged.append(entry)?;
    }
    std::fs::rename(temporary, file)?;
    Ok(())
}

pub fn list(workspace: &Path, limit: usize) -> Result<Vec<Entry>> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut entries: Vec<Entry> = log(workspace).read(|_: &Entry| true, usize::MAX)?;
    entries.reverse();
    entries.truncate(limit);
    Ok(entries)
}

pub fn forget(workspace: &Path, query: Option<&str>) -> Result<usize> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let entries: Vec<Entry> = log(workspace).read(|_: &Entry| true, usize::MAX)?;
    let keep: Vec<Entry> = match query {
        Some(query) => entries.iter().filter(|e| !e.query.eq_ignore_ascii_case(query)).cloned().collect(),
        None => Vec::new(),
    };
    let removed = entries.len() - keep.len();
    rewrite(workspace, &keep)?;
    Ok(removed)
}

fn trigrams(text: &str) -> HashSet<[char; 3]> {
    let chars: Vec<char> = format!("  {} ", text.to_lowercase()).chars().collect();
    chars.windows(3).map(|w| [w[0], w[1], w[2]]).collect()
}

pub fn similarity(a: &str, b: &str) -> f32 {
    let (x, y) = (trigrams(a), trigrams(b));
    if x.is_empty() || y.is_empty() {
        return 0.0;
    }
    let shared = x.intersection(&y).count() as f32;
    shared * 2.0 / (x.len() + y.len()) as f32
}

pub fn similar(workspace: &Path, query: &str, limit: usize) -> Vec<String> {
    let Ok(entries) = list(workspace, MAX_ENTRIES) else { return Vec::new() };
    let mut seen = HashSet::new();
    let mut scored: Vec<(f32, String)> = entries
        .into_iter()
        .filter(|e| !e.query.eq_ignore_ascii_case(query.trim()) && seen.insert(e.query.to_lowercase()))
        .map(|e| (similarity(query, &e.query), e.query))
        .filter(|(score, _)| *score >= 0.35)
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().take(limit).map(|(_, q)| q).collect()
}
