//! The troubleshooting log: written only by debug builds, bounded in size and redacted, plus a panic hook that records
//! what failed.

use anyhow::Result;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;
const MAX_LINE_CHARS: usize = 2000;

static LOCK: Mutex<()> = Mutex::new(());

fn path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("debug").join("debug.log")
}

/// Only debug builds write the troubleshooting log; release builds carry no debug logging.
pub fn enabled(workspace: &Path) -> bool {
    cfg!(debug_assertions) && crate::features::enabled(workspace, "developer.debug_log")
}

pub fn log(workspace: &Path, area: &str, message: &str) {
    if !enabled(workspace) {
        return;
    }
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let file = path(workspace);
    let written: Result<()> = (|| {
        std::fs::create_dir_all(file.parent().unwrap_or(workspace))?;
        if std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0) > MAX_LOG_BYTES {
            let old = file.with_extension("log.1");
            let _ = std::fs::remove_file(&old);
            std::fs::rename(&file, old)?;
        }
        let scanner = crate::security::leak::Scanner::for_workspace(workspace);
        let clean: String = scanner
            .redact(message)
            .0
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(MAX_LINE_CHARS)
            .collect();
        let area: String =
            area.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).take(40).collect();
        let mut handle = std::fs::OpenOptions::new().create(true).append(true).open(&file)?;
        writeln!(
            handle,
            "{} [{area}] {clean}",
            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        )?;
        Ok(())
    })();
    drop(written);
}

pub fn read(workspace: &Path, lines: usize) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path(workspace)) else { return Vec::new() };
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].iter().map(|s| s.to_string()).collect()
}

pub fn clear(workspace: &Path) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for file in [path(workspace), path(workspace).with_extension("log.1")] {
        if file.exists() {
            std::fs::remove_file(file)?;
        }
    }
    Ok(())
}

pub fn install_panic_hook(workspace: &Path) {
    let workspace = workspace.to_path_buf();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".into());
        log(&workspace, "panic", &format!("{message} at {location}"));
        previous(info);
    }));
}
