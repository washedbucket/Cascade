//! Usage statistics: tokens and time per model, summed for the statistics screen.

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Usage {
    pub at: DateTime<Utc>,
    pub model: String,
    pub mode: String,
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    pub seconds: f64,
    pub ok: bool,
    #[serde(default)]
    pub images: u32,
    #[serde(default)]
    pub tools: u32,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ModelTotals {
    pub turns: u64,
    pub failed: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub seconds: f64,
    pub local: bool,
    pub last_used: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    pub since: Option<DateTime<Utc>>,
    pub turns: u64,
    pub models: BTreeMap<String, ModelTotals>,
    pub modes: BTreeMap<String, u64>,
    pub days: BTreeMap<String, u64>,
    /// Tokens read and written per day (`YYYY-MM-DD`, UTC), for the activity map on the new chat screen.
    pub tokens: BTreeMap<String, u64>,
    /// The same for code sessions only, for the new code session screen.
    pub code_tokens: BTreeMap<String, u64>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn log(workspace: &Path) -> crate::vault::log::Log<'_> {
    crate::vault::log::Log {
        workspace,
        path: workspace.join(".cascade").join("stats").join("usage.log"),
        purpose: "usage-stats",
        id: "usage",
        max_record: 4096,
        max_file: 32 * 1024 * 1024,
    }
}

pub fn record(workspace: &Path, usage: &Usage) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut usage = usage.clone();
    usage.model = usage.model.chars().filter(|c| !c.is_control()).take(200).collect();
    usage.mode = usage.mode.chars().filter(|c| !c.is_control()).take(40).collect();
    log(workspace).append(&usage)
}

pub fn summary(workspace: &Path, days: Option<i64>) -> Result<Summary> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let since = days.map(|d| Utc::now() - Duration::days(d.clamp(1, 3650)));
    let entries: Vec<Usage> = log(workspace).read(|u: &Usage| since.is_none_or(|s| u.at >= s), usize::MAX)?;
    let mut out = Summary { since, ..Default::default() };
    for usage in entries {
        out.turns += 1;
        let totals = out.models.entry(usage.model.clone()).or_default();
        totals.turns += 1;
        totals.failed += u64::from(!usage.ok);
        totals.input_tokens += usage.input_tokens;
        totals.output_tokens += usage.output_tokens;
        totals.seconds += usage.seconds;
        totals.local = usage.model.starts_with("local:");
        totals.last_used = Some(totals.last_used.map_or(usage.at, |l| l.max(usage.at)));
        *out.modes.entry(usage.mode.clone()).or_default() += 1;
        let day = usage.at.format("%Y-%m-%d").to_string();
        let tokens = usage.input_tokens + usage.output_tokens;
        if usage.mode == "code" {
            *out.code_tokens.entry(day.clone()).or_default() += tokens;
        }
        *out.tokens.entry(day.clone()).or_default() += tokens;
        *out.days.entry(day).or_default() += 1;
    }
    Ok(out)
}

pub fn clear(workspace: &Path) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = workspace.join(".cascade").join("stats").join("usage.log");
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}
