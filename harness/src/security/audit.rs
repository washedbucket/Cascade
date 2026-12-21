//! The audit log: a sealed, redacted record of what the assistant did, bounded in size.

use super::guard::{Action, Assessment, Decision, Risk};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PURPOSE: &str = "audit";
const ID: &str = "workspace";
pub const MAX_RECORD_BYTES: usize = 64 * 1024;
pub const MAX_LOG_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub at: DateTime<Utc>,
    pub actor: String,
    pub action: Action,
    pub risk: Risk,
    pub decision: Decision,
    pub reasons: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_point: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("audit").join("actions.log")
}

fn log(workspace: &Path, path: PathBuf) -> crate::vault::log::Log<'_> {
    crate::vault::log::Log {
        workspace,
        path,
        purpose: PURPOSE,
        id: ID,
        max_record: MAX_RECORD_BYTES,
        max_file: MAX_LOG_BYTES,
    }
}

fn rotate(workspace: &Path) -> Result<()> {
    let current = path(workspace);
    if current.exists() && std::fs::metadata(&current)?.len() > MAX_LOG_BYTES / 2 {
        let previous = current.with_extension("log.1");
        if previous.exists() {
            std::fs::remove_file(&previous)?;
        }
        std::fs::rename(&current, previous)?;
    }
    Ok(())
}

pub fn record(
    workspace: &Path,
    actor: &str,
    action: &Action,
    assessment: &Assessment,
    outcome: Option<&str>,
    restore_point: Option<&str>,
    session: Option<&str>,
) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    rotate(workspace)?;
    let mut action = action.clone();
    action.detail = crate::security::leak::Scanner::for_workspace(workspace).redact(&action.detail).0;
    action.detail = action.detail.chars().take(4000).collect();
    let entry = Entry {
        at: Utc::now(),
        actor: actor.chars().take(200).collect(),
        action,
        risk: assessment.risk,
        decision: assessment.decision,
        reasons: assessment.reasons.clone(),
        outcome: outcome.map(|o| o.chars().take(2000).collect()),
        restore_point: restore_point.map(str::to_string),
        session: session.map(str::to_string),
    };
    log(workspace, path(workspace)).append(&entry)
}

pub fn read(workspace: &Path, limit: usize) -> Result<Vec<Entry>> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = Vec::new();
    for file in [path(workspace).with_extension("log.1"), path(workspace)] {
        entries.extend(log(workspace, file).read::<Entry>(|_| true, usize::MAX)?);
    }
    let skip = entries.len().saturating_sub(limit);
    Ok(entries.split_off(skip))
}
