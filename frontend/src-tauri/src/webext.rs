//! Extensions for Cascade's browsers: the sheet beside the browser panel lists, adds, turns off and removes them.
//! The set lives in `store()` (a folder under the user's data directory); a disabled extension moves to a sibling
//! folder, and the desktop's browser panel loads the enabled ones. Manifest V2 and V3 are read; permissions the system
//! webview does not offer are listed as unsupported.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Extension {
    pub name: String,
    pub version: String,
    pub manifest_version: u8,
    pub background: String,
    pub permissions: Vec<String>,
    pub host_permissions: Vec<String>,
    pub content_scripts: usize,
    pub rules: usize,
    pub unsupported: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Installed {
    pub id: String,
    pub enabled: bool,
    pub extension: Result<Extension, String>,
}

const BROWSER_LAYER: &[&str] = &[
    "tabs",
    "windows",
    "webRequestBlocking",
    "contextMenus",
    "sidePanel",
    "tabGroups",
    "bookmarks",
    "history",
    "downloads",
    "sessions",
    "topSites",
    "omnibox",
    "pageCapture",
    "tabCapture",
    "debugger",
    "offscreen",
];

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn inspect(folder: &Path) -> Result<Extension, String> {
    let manifest = read_json(&folder.join("manifest.json"))?;
    let version = manifest.get("manifest_version").and_then(Value::as_f64).unwrap_or(0.0) as u8;
    if !matches!(version, 2 | 3) {
        return Err(format!("manifest_version {version} is not 2 or 3"));
    }
    let text_of = |key: &str| manifest.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let background = match manifest.get("background") {
        Some(b) if b.get("service_worker").is_some() => "service_worker".to_string(),
        Some(b) if b.get("scripts").is_some() => "scripts".to_string(),
        Some(b) if b.get("page").is_some() => "page".to_string(),
        _ => String::new(),
    };
    if version == 3 && matches!(background.as_str(), "scripts" | "page") {
        return Err("a Manifest V3 extension needs background.service_worker, not scripts or a page".into());
    }
    let mut permissions = strings(manifest.get("permissions"));
    let mut host_permissions = strings(manifest.get("host_permissions"));
    if version == 2 {
        let (hosts, apis): (Vec<String>, Vec<String>) =
            permissions.into_iter().partition(|p| p.contains("://") || p == "<all_urls>");
        permissions = apis;
        host_permissions.extend(hosts);
    }
    let mut unsupported: Vec<String> =
        permissions.iter().filter(|p| BROWSER_LAYER.contains(&p.as_str())).cloned().collect();
    if ["action", "browser_action", "page_action"]
        .iter()
        .any(|k| manifest.get(k).and_then(|a| a.get("default_popup")).is_some())
    {
        unsupported.push("action popup".into());
    }
    let mut rules = 0;
    if let Some(resources) =
        manifest.get("declarative_net_request").and_then(|d| d.get("rule_resources")).and_then(Value::as_array)
    {
        for resource in resources.iter().filter(|r| r.get("enabled").and_then(Value::as_bool).unwrap_or(true)) {
            let id = resource.get("id").and_then(Value::as_str).unwrap_or("rules");
            let path = resource.get("path").and_then(Value::as_str).unwrap_or("");
            let list =
                read_json(&folder.join(path.trim_start_matches('/'))).map_err(|e| format!("ruleset {id}: {e}"))?;
            rules += list.as_array().map_or(0, Vec::len);
        }
    }
    Ok(Extension {
        version: text_of("version"),
        manifest_version: version,
        background,
        permissions,
        host_permissions,
        content_scripts: manifest.get("content_scripts").and_then(Value::as_array).map_or(0, Vec::len),
        rules,
        unsupported,
        name: localized(folder, &manifest, text_of("name")),
    })
}

fn localized(folder: &Path, manifest: &Value, text: String) -> String {
    let Some(key) = text.strip_prefix("__MSG_").and_then(|k| k.strip_suffix("__")) else { return text };
    let locale = manifest.get("default_locale").and_then(Value::as_str).unwrap_or("en");
    let Ok(messages) = read_json(&folder.join("_locales").join(locale).join("messages.json")) else { return text };
    let Some(items) = messages.as_object() else { return text };
    let found = items
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .and_then(|(_, v)| v.get("message"))
        .and_then(Value::as_str);
    found.map_or(text.clone(), str::to_string)
}

pub fn store() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("Cascade").join("browser-extensions")
}

fn off_store(store: &Path) -> PathBuf {
    store.with_file_name("browser-extensions-off")
}

pub fn installed(store: &Path) -> Vec<Installed> {
    let mut all = Vec::new();
    for (dir, enabled) in [(store.to_path_buf(), true), (off_store(store), false)] {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten().filter(|e| e.path().is_dir()) {
            all.push(Installed {
                id: entry.file_name().to_string_lossy().into_owned(),
                enabled,
                extension: inspect(&entry.path()),
            });
        }
    }
    all.sort_by(|a, b| a.id.cmp(&b.id));
    all
}

pub fn add(store: &Path, source: &Path) -> Result<String, String> {
    let extension = inspect(source)?;
    let id: String = format!("{}-{}", extension.name, extension.version)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' })
        .take(80)
        .collect();
    let id =
        if id.trim_matches(|c| c == '_' || c == '-' || c == '.').is_empty() { "extension".to_string() } else { id };
    let target = store.join(&id);
    if source.canonicalize().ok() == target.canonicalize().ok() {
        return Ok(id);
    }
    for old in [target.clone(), off_store(store).join(&id)] {
        if old.exists() {
            std::fs::remove_dir_all(&old).map_err(|e| format!("{}: {e}", old.display()))?;
        }
    }
    copy_tree(source, &target, 0).inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&target);
    })?;
    Ok(id)
}

fn copy_tree(from: &Path, to: &Path, depth: usize) -> Result<(), String> {
    if depth > 32 {
        return Err(format!("{}: folders nest too deep", from.display()));
    }
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for entry in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?.flatten() {
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        if kind.is_dir() {
            copy_tree(&src, &dst, depth + 1)?;
        } else if kind.is_file() {
            std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
        }
    }
    Ok(())
}

fn checked(id: &str) -> Result<&str, String> {
    if id.is_empty() || id.starts_with('.') || id.contains(['/', '\\', ':']) {
        return Err(format!("`{id}` is not an extension id"));
    }
    Ok(id)
}

pub fn set_enabled(store: &Path, id: &str, on: bool) -> Result<(), String> {
    let id = checked(id)?;
    let (from, to) =
        if on { (off_store(store).join(id), store.join(id)) } else { (store.join(id), off_store(store).join(id)) };
    if !from.is_dir() {
        return if to.is_dir() { Ok(()) } else { Err(format!("there is no extension {id}")) };
    }
    std::fs::create_dir_all(to.parent().unwrap_or(store)).map_err(|e| e.to_string())?;
    std::fs::rename(&from, &to).map_err(|e| format!("{}: {e}", from.display()))
}

pub fn remove(store: &Path, id: &str) -> Result<(), String> {
    let id = checked(id)?;
    for dir in [store.join(id), off_store(store).join(id)] {
        if dir.is_dir() {
            std::fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
    }
    Ok(())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn webext_list() -> Result<Vec<Value>, String> {
    Ok(installed(&store())
        .into_iter()
        .map(|i| match i.extension {
            Ok(e) => json!({
                "id": i.id, "enabled": i.enabled, "name": e.name, "version": e.version, "manifest": e.manifest_version,
                "background": e.background, "permissions": e.permissions, "hosts": e.host_permissions,
                "scripts": e.content_scripts, "rules": e.rules,
                "unsupported": e.unsupported, "error": null,
            }),
            Err(error) => json!({ "id": i.id, "enabled": i.enabled, "name": i.id, "error": error }),
        })
        .collect())
}

/// Copies the unpacked extension in `path` (the folder holding manifest.json) into the store.
#[tauri::command(async, rename_all = "snake_case")]
pub fn webext_add(path: String) -> Result<String, String> {
    add(&store(), Path::new(&path))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn webext_toggle(id: String, on: bool) -> Result<(), String> {
    set_enabled(&store(), &id, on)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn webext_remove(id: String) -> Result<(), String> {
    remove(&store(), &id)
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
        .command("webext_list", |_args, _app| host::reply(webext_list()))
        .command("webext_add", |args, _app| host::reply(webext_add(host::arg::<String>(&args, "path")?)))
        .command("webext_toggle", |args, _app| {
            host::reply(webext_toggle(host::arg::<String>(&args, "id")?, host::arg::<bool>(&args, "on")?))
        })
        .command("webext_remove", |args, _app| host::reply(webext_remove(host::arg::<String>(&args, "id")?)))
}
