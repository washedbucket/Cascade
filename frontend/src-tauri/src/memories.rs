//! The memory screen's commands: what Cascade remembers about the user, editing and deleting memories, and importing
//! data from other assistants.

use crate::turns::workspace;
use cascade_cli::memory::{self, Memory, Settings, import};
use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

fn text(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[derive(Debug, Serialize)]
pub struct MemoryState {
    pub settings: Settings,
    pub items: Vec<Memory>,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn memory_state() -> Result<MemoryState, String> {
    let workspace = workspace().map_err(text)?;
    let store = memory::load(&workspace).map_err(text)?;
    Ok(MemoryState { settings: store.settings, items: store.items })
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn memory_settings(settings: Settings) -> Result<Settings, String> {
    let workspace = workspace().map_err(text)?;
    memory::save_settings(&workspace, settings).map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn memory_add(text_value: String) -> Result<Memory, String> {
    let workspace = workspace().map_err(text)?;
    memory::add(&workspace, None, &text_value, "Manual", None).map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn memory_edit(id: String, text_value: String) -> Result<Memory, String> {
    let workspace = workspace().map_err(text)?;
    memory::edit(&workspace, &id, &text_value).map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn memory_delete(id: String) -> Result<(), String> {
    let workspace = workspace().map_err(text)?;
    memory::remove(&workspace, &id).map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn import_data(app: AppHandle, source: String) -> Result<Option<import::Report>, String> {
    let workspace = workspace().map_err(text)?;
    let kind = import::Source::parse(&source).map_err(text)?;
    let extensions: &[&str] = match kind {
        import::Source::ChatGPT | import::Source::Claude | import::Source::Gemini => &["zip", "json"],
        import::Source::Notion | import::Source::Obsidian => &["zip", "md", "markdown", "txt"],
    };
    let picker = app
        .dialog()
        .file()
        .set_title(format!("Choose a {source} export"))
        .add_filter(format!("{source} export"), extensions);
    let Some(chosen) =
        tauri::async_runtime::spawn_blocking(move || picker.blocking_pick_file()).await.map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let path = chosen.into_path().map_err(|e| e.to_string())?;
    let report = tauri::async_runtime::spawn_blocking(move || import::run(&workspace, kind, &path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(text)?;
    Ok(Some(report))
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
        .command("memory_state", |_args, _app| host::reply(memory_state()))
        .command("memory_settings", |args, _app| {
            host::reply(memory_settings(host::arg::<Settings>(&args, "settings")?))
        })
        .command("memory_add", |args, _app| host::reply(memory_add(host::arg::<String>(&args, "text_value")?)))
        .command("memory_edit", |args, _app| {
            host::reply(memory_edit(host::arg::<String>(&args, "id")?, host::arg::<String>(&args, "text_value")?))
        })
        .command("memory_delete", |args, _app| host::reply(memory_delete(host::arg::<String>(&args, "id")?)))
}
