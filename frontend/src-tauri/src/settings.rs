//! Settings commands for extensions (plugins, mods, themes), the DNS resolver, offline maps and the study tools.

use cascade_cli::network::{self, dns};
use cascade_cli::{extensions, features, skills};
use serde::Serialize;
use std::path::PathBuf;
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

fn workspace() -> Result<PathBuf, String> {
    crate::turns::workspace().map_err(|e| format!("{e:#}"))
}

fn text(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[derive(Serialize)]
pub struct Listed<T> {
    #[serde(flatten)]
    item: T,
    on: bool,
}

#[derive(Serialize)]
pub struct Catalog {
    skills: Vec<Listed<skills::Skill>>,
    plugins: Vec<Listed<extensions::PluginManifest>>,
    errors: Vec<String>,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn extensions_catalog() -> Result<Catalog, String> {
    let workspace = workspace()?;
    let s = skills::catalog(&workspace);
    let p = extensions::catalog(&workspace);
    let on =
        |kind: &str, name: &str, builtin: bool| builtin || features::enabled(&workspace, &format!("{kind}.{name}"));
    Ok(Catalog {
        skills: s.skills.into_iter().map(|item| Listed { on: on("skill", &item.name, item.builtin), item }).collect(),
        plugins: p
            .plugins
            .into_iter()
            .map(|item| Listed { on: on("plugin", &item.name, item.builtin), item })
            .collect(),
        errors: s.errors.into_iter().chain(p.errors).collect(),
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn extension_import(app: AppHandle, manifest: bool) -> Result<Option<String>, String> {
    let workspace = workspace()?;
    let dialog = app.dialog().file();
    let chosen = if manifest {
        let picker = dialog.set_title("Choose a plugin.yaml").add_filter("Plugin manifest", &["yaml", "yml"]);
        tauri::async_runtime::spawn_blocking(move || picker.blocking_pick_file()).await.map_err(|e| e.to_string())?
    } else {
        let picker = dialog.set_title("Choose a skill or plugin folder");
        tauri::async_runtime::spawn_blocking(move || crate::pick_folder(picker)).await.map_err(|e| e.to_string())?
    };
    let Some(chosen) = chosen else { return Ok(None) };
    let path = chosen.into_path().map_err(|e| e.to_string())?;
    let folder =
        if path.is_file() { path.parent().map(PathBuf::from).ok_or("the manifest has no folder")? } else { path };
    let installed = tauri::async_runtime::spawn_blocking(move || {
        if folder.join("plugin.yaml").is_file() {
            extensions::install_local(&workspace, &folder)
        } else {
            skills::install_local(&workspace, &folder)
        }
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(text)?;
    Ok(installed.file_name().map(|n| n.to_string_lossy().into_owned()))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn maps_local_import(app: AppHandle) -> Result<Option<cascade_cli::osm::Region>, String> {
    let workspace = workspace()?;
    let picker = app
        .dialog()
        .file()
        .set_title("Choose an OpenStreetMap extract (.osm.pbf)")
        .add_filter("OpenStreetMap", &["pbf"]);
    let Some(chosen) =
        tauri::async_runtime::spawn_blocking(move || picker.blocking_pick_file()).await.map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let path = chosen.into_path().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || cascade_cli::osm::import(&workspace, &path))
        .await
        .map_err(|e| e.to_string())?
        .map(Some)
        .map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mods_themes() -> Result<Vec<cascade_cli::mods::ModTheme>, String> {
    Ok(cascade_cli::mods::themes(&workspace()?))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn mods_import(app: AppHandle) -> Result<Option<cascade_cli::mods::Manifest>, String> {
    let workspace = workspace()?;
    let picker = app.dialog().file().set_title("Choose a cascade-mod.toml").add_filter("Cascade mod", &["toml"]);
    let Some(chosen) =
        tauri::async_runtime::spawn_blocking(move || picker.blocking_pick_file()).await.map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let path = chosen.into_path().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || cascade_cli::mods::install(&workspace, &path))
        .await
        .map_err(|e| e.to_string())?
        .map(Some)
        .map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn plugin_remove(name: String) -> Result<(), String> {
    extensions::remove(&workspace()?, &name).map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn network_resolver(resolver: dns::Resolver) -> Result<network::Policy, String> {
    network::set_resolver(&workspace()?, resolver).map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn study_get(session_id: String) -> Result<cascade_cli::study::Study, String> {
    cascade_cli::study::load(&workspace()?, &session_id).map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn study_grade(
    session_id: String,
    deck: String,
    card: usize,
    knew: bool,
) -> Result<cascade_cli::study::Study, String> {
    cascade_cli::study::grade(&workspace()?, &session_id, &deck, card, knew).map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn study_reset(session_id: String, deck: String) -> Result<cascade_cli::study::Study, String> {
    cascade_cli::study::reset(&workspace()?, &session_id, &deck).map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn study_remove(session_id: String, deck: String) -> Result<cascade_cli::study::Study, String> {
    cascade_cli::study::remove(&workspace()?, &session_id, &deck).map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn commands_list() -> Result<Vec<cascade_cli::commands::Command>, String> {
    Ok(cascade_cli::commands::catalog(&workspace()?))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn compact_session(
    session_id: String,
    model: String,
    mode: String,
    focus: Option<String>,
) -> Result<bool, String> {
    crate::turns::compact_now(session_id, model, mode, focus).await
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn context_usage(
    session_id: Option<String>,
    model: String,
    mode: String,
) -> Result<crate::turns::ContextUsage, String> {
    crate::turns::context_usage(session_id, model, mode)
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
        .command("extensions_catalog", |_args, _app| host::reply(extensions_catalog()))
        .command("mods_themes", |_args, _app| host::reply(mods_themes()))
        .command("plugin_remove", |args, _app| host::reply(plugin_remove(host::arg::<String>(&args, "name")?)))
        .command("network_resolver", |args, _app| {
            host::reply(network_resolver(host::arg::<dns::Resolver>(&args, "resolver")?))
        })
        .command("study_get", |args, _app| host::reply(study_get(host::arg::<String>(&args, "session_id")?)))
        .command("study_grade", |args, _app| {
            host::reply(study_grade(
                host::arg::<String>(&args, "session_id")?,
                host::arg::<String>(&args, "deck")?,
                host::arg::<usize>(&args, "card")?,
                host::arg::<bool>(&args, "knew")?,
            ))
        })
        .command("study_reset", |args, _app| {
            host::reply(study_reset(host::arg::<String>(&args, "session_id")?, host::arg::<String>(&args, "deck")?))
        })
        .command("study_remove", |args, _app| {
            host::reply(study_remove(host::arg::<String>(&args, "session_id")?, host::arg::<String>(&args, "deck")?))
        })
        .command("commands_list", |_args, _app| host::reply(commands_list()))
        .command("compact_session", |args, _app| {
            host::reply(host::block_on(compact_session(
                host::arg::<String>(&args, "session_id")?,
                host::arg::<String>(&args, "model")?,
                host::arg::<String>(&args, "mode")?,
                host::arg::<Option<String>>(&args, "focus")?,
            )))
        })
        .command("context_usage", |args, _app| {
            host::reply(context_usage(
                host::arg::<Option<String>>(&args, "session_id")?,
                host::arg::<String>(&args, "model")?,
                host::arg::<String>(&args, "mode")?,
            ))
        })
}
