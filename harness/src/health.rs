//! Health of the running app: unclean exits noticed on the next start, panics turned into errors, and memory pressure
//! readings.

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Marker {
    pid: u32,
    started: DateTime<Utc>,
    version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Panic {
    pub at: DateTime<Utc>,
    pub location: String,
    pub thread: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UncleanExit {
    pub started: DateTime<Utc>,
    pub version: String,
    pub last_panic: Option<Panic>,
}

fn marker_path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("running")
}

fn panic_path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("last-panic")
}

fn alive(pid: u32) -> bool {
    let mut system = sysinfo::System::new();
    let pid = sysinfo::Pid::from_u32(pid);
    system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
    system.process(pid).is_some()
}

pub fn start(workspace: &Path) -> Result<Option<UncleanExit>> {
    std::fs::create_dir_all(workspace.join(".cascade"))?;
    let previous: Option<Marker> =
        std::fs::read(marker_path(workspace)).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let unclean = previous.filter(|m| m.pid != std::process::id() && !alive(m.pid)).map(|m| UncleanExit {
        started: m.started,
        version: m.version,
        last_panic: last_panic(workspace),
    });
    let marker = Marker { pid: std::process::id(), started: Utc::now(), version: env!("CARGO_PKG_VERSION").into() };
    crate::config::write_atomic(&marker_path(workspace), &serde_json::to_vec(&marker)?)?;
    Ok(unclean)
}

pub fn stop(workspace: &Path) {
    let _ = std::fs::remove_file(marker_path(workspace));
}

pub fn last_panic(workspace: &Path) -> Option<Panic> {
    std::fs::read(panic_path(workspace)).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

pub fn clear_panic(workspace: &Path) {
    let _ = std::fs::remove_file(panic_path(workspace));
}

pub fn install(workspace: &Path) {
    let workspace = workspace.to_path_buf();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location =
            info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_else(|| "unknown".into());
        let thread = std::thread::current().name().unwrap_or("unnamed").chars().take(60).collect();
        let record = Panic { at: Utc::now(), location, thread };
        if let Ok(bytes) = serde_json::to_vec(&record) {
            let _ = std::fs::write(panic_path(&workspace), bytes);
        }
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        crate::debug::log(&workspace, "panic", &format!("{message} at {}", record.location));
        previous(info);
    }));
}

pub fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
        Ok(result) => result,
        Err(_) => anyhow::bail!("this step failed unexpectedly and was stopped; Cascade keeps running"),
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Memory {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub process_bytes: u64,
    pub pressure: Pressure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Pressure {
    Normal,
    High,
    Critical,
}

pub fn pressure_for(total: u64, available: u64) -> Pressure {
    if total == 0 {
        return Pressure::Normal;
    }
    let free = available as f64 / total as f64;
    if free < 0.05 || available < 512 << 20 {
        Pressure::Critical
    } else if free < 0.12 || available < 1536 << 20 {
        Pressure::High
    } else {
        Pressure::Normal
    }
}

pub fn memory() -> Memory {
    let mut system = sysinfo::System::new();
    system.refresh_memory();
    let pid = sysinfo::Pid::from_u32(std::process::id());
    system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
    let process_bytes = system.process(pid).map(|p| p.memory()).unwrap_or(0);
    let (total, available) = (system.total_memory(), system.available_memory());
    Memory { total_bytes: total, available_bytes: available, process_bytes, pressure: pressure_for(total, available) }
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub memory: Memory,
    pub engine_recoveries: usize,
    pub lockdown: bool,
}

pub fn status(workspace: &Path) -> Status {
    Status {
        memory: memory(),
        engine_recoveries: crate::engine::service::recoveries(),
        lockdown: crate::security::guard::lockdown(workspace),
    }
}
