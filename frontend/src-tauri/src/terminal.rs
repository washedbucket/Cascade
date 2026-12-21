//! The title bar's terminal: a real pseudo-terminal drawn by Cascade's own emulator (cascade-term, shared with the IDE)
//! inside the window, instead of opening the system terminal.

use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use tauri::{AppHandle, Emitter};

const EVENT: &str = "cascade://pty";

struct Pty {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
}

static PTYS: Mutex<Option<HashMap<u32, Pty>>> = Mutex::new(None);
static NEXT: AtomicU32 = AtomicU32::new(1);

#[derive(Clone, serde::Serialize)]
struct PtyEvent {
    id: u32,
    data: Option<String>,
    exited: bool,
}

#[derive(serde::Serialize)]
pub struct Opened {
    id: u32,
    shell: String,
    cwd: String,
}

fn default_shell() -> String {
    if cfg!(windows) {
        // PowerShell first: it is on every Windows and reads better than cmd.
        cascade_cli::agents::locate("pwsh")
            .or_else(|| cascade_cli::agents::locate("powershell"))
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into()))
    } else {
        std::env::var("SHELL").unwrap_or_else(|_| {
            if cfg!(any(target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly")) {
                "/bin/sh"
            } else {
                "/bin/bash"
            }
            .into()
        })
    }
}

/// Keys and tokens of the app's own environment stay out of the user's shell.
fn is_secret(key: &str) -> bool {
    let k = key.to_ascii_uppercase();
    ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIAL"].iter().any(|w| k.contains(w))
}

fn with<T>(f: impl FnOnce(&mut HashMap<u32, Pty>) -> T) -> T {
    let mut guard = PTYS.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(HashMap::new))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn pty_open(app: AppHandle, cols: u16, rows: u16, cwd: Option<String>) -> Result<Opened, String> {
    let cwd = match cwd.filter(|c| !c.trim().is_empty()) {
        Some(c) => PathBuf::from(c),
        None => crate::turns::workspace().unwrap_or_else(|_| std::env::current_dir().unwrap_or_default()),
    };
    let pair = native_pty_system()
        .openpty(PtySize { rows: rows.max(2), cols: cols.max(2), pixel_width: 0, pixel_height: 0 })
        .map_err(|e| e.to_string())?;
    let shell = default_shell();
    let mut cmd = CommandBuilder::new(&shell);
    cmd.cwd(&cwd);
    for (k, _) in std::env::vars() {
        if is_secret(&k) {
            cmd.env_remove(&k);
        }
    }
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "Cascade");
    let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    with(|m| m.insert(id, Pty { master: pair.master, writer, child }));
    std::thread::spawn(move || {
        let mut buf = [0u8; 16384];
        let mut pending: Vec<u8> = Vec::new();
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    pending.extend_from_slice(&buf[..n]);
                    // Hold back a split UTF-8 sequence until its last byte arrives.
                    let valid = match std::str::from_utf8(&pending) {
                        Ok(_) => pending.len(),
                        Err(e) if e.error_len().is_none() => e.valid_up_to(),
                        Err(e) => e.valid_up_to() + e.error_len().unwrap_or(1),
                    };
                    let chunk: Vec<u8> = pending.drain(..valid).collect();
                    let _ = app.emit(
                        EVENT,
                        PtyEvent { id, data: Some(String::from_utf8_lossy(&chunk).into_owned()), exited: false },
                    );
                }
            }
        }
        with(|m| m.remove(&id));
        let _ = app.emit(EVENT, PtyEvent { id, data: None, exited: true });
    });
    Ok(Opened { id, shell, cwd: cwd.display().to_string() })
}

#[tauri::command(rename_all = "snake_case")]
pub fn pty_write(id: u32, data: String) -> Result<(), String> {
    with(|m| match m.get_mut(&id) {
        Some(p) => p.writer.write_all(data.as_bytes()).and_then(|_| p.writer.flush()).map_err(|e| e.to_string()),
        None => Err("the terminal has closed".into()),
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn pty_resize(id: u32, cols: u16, rows: u16) -> Result<(), String> {
    with(|m| match m.get(&id) {
        Some(p) => p
            .master
            .resize(PtySize { rows: rows.max(2), cols: cols.max(2), pixel_width: 0, pixel_height: 0 })
            .map_err(|e| e.to_string()),
        None => Ok(()),
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn pty_close(id: u32) {
    if let Some(mut p) = with(|m| m.remove(&id)) {
        let _ = p.child.kill();
    }
}

/// lwlaf:begin
/// This module's commands on LwLaF, called the same way the frontend calls them through Tauri.
///
/// Note:
///
/// lwlaf:end
pub(crate) fn lwlaf_commands(builder: lwlaf::Builder) -> lwlaf::Builder {
    use crate::host;
    builder
        .command("pty_write", |args, _app| {
            host::reply(pty_write(host::arg::<u32>(&args, "id")?, host::arg::<String>(&args, "data")?))
        })
        .command("pty_resize", |args, _app| {
            host::reply(pty_resize(
                host::arg::<u32>(&args, "id")?,
                host::arg::<u16>(&args, "cols")?,
                host::arg::<u16>(&args, "rows")?,
            ))
        })
        .command("pty_close", |args, _app| {
            pty_close(host::arg::<u32>(&args, "id")?);
            Ok(serde_json::Value::Null)
        })
}
