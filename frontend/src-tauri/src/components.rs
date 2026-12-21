//! The parts of Cascade the installer set up (components.json next to the app). A part left out is hidden in the
//! window; Settings > About turns parts back on. Without the file (a portable copy, a development build) every part
//! is on.

use std::collections::BTreeMap;
use std::path::PathBuf;

pub const PARTS: [&str; 5] = ["studio", "create", "train", "code", "browser"];

fn path() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("components.json")))
}

pub fn load() -> BTreeMap<String, bool> {
    let saved: BTreeMap<String, bool> = path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let mut parts: BTreeMap<String, bool> = PARTS.iter().map(|p| (p.to_string(), true)).collect();
    parts.extend(saved);
    parts
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn set_components(parts: BTreeMap<String, bool>) -> Result<BTreeMap<String, bool>, String> {
    let mut all = load();
    for (key, on) in parts {
        if PARTS.contains(&key.as_str()) {
            all.insert(key, on);
        }
    }
    let path = path().ok_or("Cascade's folder is unknown")?;
    std::fs::write(&path, serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(all)
}

/// Started by Windows at sign-in (`--tray`, a part chosen in the installer): stay in the tray until opened.
pub fn start_hidden(app: &tauri::App) {
    use tauri::Manager;
    if std::env::args().any(|a| a == "--tray")
        && let Some(window) = app.get_webview_window("main")
    {
        let _ = window.hide();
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
    builder.command("set_components", |args, _app| {
        host::reply(set_components(host::arg::<BTreeMap<String, bool>>(&args, "parts")?))
    })
}
