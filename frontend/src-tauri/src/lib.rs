//! The Cascade desktop app's Rust side: every Tauri command the interface calls, the app's start-up (single instance,
//! deep links, tray, updater, profile overlay) and the state it shares between commands.

mod appearance;
mod audio;
mod browser;
mod components;
mod deeplink;
mod dock;
#[cfg(desktop)]
mod embedded;
mod gallery;
mod host;
mod images;
mod lwlaf_commands;
mod memories;
mod meshes;
#[cfg(mobile)]
mod mobile;
mod models;
mod pilot;
mod search;
mod settings;
mod shield;
mod speech;
mod terminal;
mod toolkit;
mod training;
#[cfg(desktop)]
mod tray;
mod turns;
#[cfg(desktop)]
mod updates;
mod viewers;
#[cfg(mobile)]
use mobile::{tray, updates};
mod wallet;
mod web;
mod webext;

use cascade_cli::flow::{self, exec};
use cascade_cli::{api, config, extensions, hardware, model, network, session, skills};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Clone, Serialize)]
struct Bootstrap {
    workspace: String,
    network: network::Policy,
    config: config::CascadeConfig,
    hardware: hardware::HardwareProfile,
    sessions: Vec<session::SessionSummary>,
    models: Vec<model::ModelInfo>,
    providers: Vec<(String, Option<String>)>,
    skills: Vec<skills::Skill>,
    plugins: Vec<extensions::PluginManifest>,
    components: std::collections::BTreeMap<String, bool>,
}

fn workspace() -> anyhow::Result<PathBuf> {
    turns::workspace()
}

#[tauri::command(async, rename_all = "snake_case")]
fn bootstrap() -> Result<Bootstrap, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    // Temporary chats end with the window that had them.
    let _ = session::purge_temporary(&workspace);
    let data = Bootstrap {
        workspace: workspace.display().to_string(),
        network: network::load(&workspace).map_err(|e| e.to_string())?,
        config: config::load(&workspace).map_err(|e| e.to_string())?,
        hardware: hardware::detect(),
        sessions: session::list(&workspace).map_err(|e| e.to_string())?,
        models: model::local(&workspace),
        providers: api::list(&workspace).map_err(|e| e.to_string())?,
        skills: skills::list(&workspace).map_err(|e| e.to_string())?,
        plugins: extensions::all(&workspace).map_err(|e| e.to_string())?,
        components: components::load(),
    };
    Ok(data)
}

#[tauri::command(async, rename_all = "snake_case")]
fn save_config(
    config_value: config::CascadeConfig,
    confirm_bypass: Option<bool>,
) -> Result<config::CascadeConfig, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    config::apply_update(&workspace, config_value, confirm_bypass.unwrap_or(false)).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn new_session(mode: String, model: Option<String>) -> Result<session::Session, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    let value = session::new("New chat", model, mode);
    session::save(&workspace, &value).map_err(|e| e.to_string())?;
    Ok(value)
}

#[tauri::command(async, rename_all = "snake_case")]
fn load_session(id: String) -> Result<session::Session, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    session::load(&workspace, &id).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn list_sessions() -> Result<Vec<session::SessionSummary>, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    session::list(&workspace).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn rename_session(id: String, title: String) -> Result<session::SessionSummary, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    session::rename(&workspace, &id, &title).map(|s| session::SessionSummary::from(&s)).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn pin_session(id: String, pinned: bool) -> Result<session::SessionSummary, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    session::set_pinned(&workspace, &id, pinned)
        .map(|s| session::SessionSummary::from(&s))
        .map_err(|e| format!("{e:#}"))
}

/// Pins message `index` as a chapter (`kind` "chapter") or to the top of the chat ("chat"), or unpins it.
#[tauri::command(async, rename_all = "snake_case")]
fn pin_message(
    id: String,
    index: usize,
    kind: Option<String>,
    title: Option<String>,
) -> Result<session::Session, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    let pin = match kind.as_deref() {
        Some("chapter") => Some(session::PinKind::Chapter),
        Some("chat") => Some(session::PinKind::Chat),
        _ => None,
    }
    .map(|kind| session::Pin { kind, title: title.unwrap_or_default() });
    session::pin_message(&workspace, &id, index, pin).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn fork_session(id: String, mode: Option<String>) -> Result<session::Session, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    if let Some(mode) = &mode {
        skills::validate_mode(mode).map_err(|e| format!("{e:#}"))?;
    }
    session::fork(&workspace, &id, mode.as_deref()).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn fork_session_from(id: String, shown: usize) -> Result<session::Session, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    let source = session::load(&workspace, &id).map_err(|e| format!("{e:#}"))?;
    let index = session::shown_position(&source, shown).ok_or("there is no message at that position")?;
    session::fork_from(&workspace, &id, index).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn archive_session(id: String, archived: bool) -> Result<session::SessionSummary, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    session::set_archived(&workspace, &id, archived)
        .map(|s| session::SessionSummary::from(&s))
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn list_archived_sessions() -> Result<Vec<session::SessionSummary>, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    session::list_archived(&workspace).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn session_markdown(id: String) -> Result<String, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    session::load(&workspace, &id).map(|s| session::markdown(&s)).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn delete_session(id: String) -> Result<(), String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    session::delete(&workspace, &id).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn delete_all_sessions() -> Result<usize, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    session::delete_all(&workspace).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn export_sessions() -> Result<String, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    let all = session::export_all(&workspace).map_err(|e| format!("{e:#}"))?;
    serde_json::to_string_pretty(&all).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn get_mode_instructions(mode: String) -> Result<String, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    skills::mode_instructions(&workspace, &mode).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn set_mode_instructions(mode: String, instructions: String) -> Result<(), String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    skills::set_instructions(&workspace, &mode, instructions).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
async fn send_message(app: tauri::AppHandle, request: turns::SendRequest) -> Result<turns::Started, String> {
    turns::send(app, request).await
}

#[tauri::command(async, rename_all = "snake_case")]
async fn index_crawl(
    urls: Vec<String>,
    pages: Option<usize>,
    depth: Option<usize>,
) -> Result<cascade_cli::crawl::CrawlReport, String> {
    let workspace = turns::workspace().map_err(|e| format!("{e:#}"))?;
    let options = cascade_cli::crawl::CrawlOptions {
        max_pages: pages.unwrap_or(40),
        max_depth: depth.unwrap_or(2),
        ..Default::default()
    };
    cascade_cli::network::firewall::within(
        cascade_cli::network::firewall::Part::Assistant,
        cascade_cli::crawl::crawl(&workspace, &urls, &options),
    )
    .await
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn index_stats() -> Result<cascade_cli::crawl::Stats, String> {
    cascade_cli::crawl::stats(&turns::workspace().map_err(|e| format!("{e:#}"))?).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn index_forget(host: String) -> Result<usize, String> {
    cascade_cli::crawl::forget(&turns::workspace().map_err(|e| format!("{e:#}"))?, &host).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn brain_notes() -> Result<Vec<cascade_cli::brain::Note>, String> {
    cascade_cli::brain::list(&turns::workspace().map_err(fail_text)?).map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
fn brain_save(
    kind: String,
    title: String,
    body: String,
    links: Option<Vec<String>>,
    pinned: Option<bool>,
) -> Result<cascade_cli::brain::Note, String> {
    let kind = cascade_cli::brain::Kind::parse(&kind).ok_or_else(|| format!("{kind} is not a note kind"))?;
    cascade_cli::brain::put(
        &turns::workspace().map_err(fail_text)?,
        kind,
        &title,
        &body,
        &links.unwrap_or_default(),
        pinned,
    )
    .map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
fn brain_update(id: String, change: cascade_cli::brain::Change) -> Result<cascade_cli::brain::Note, String> {
    cascade_cli::brain::update(&turns::workspace().map_err(fail_text)?, &id, &change).map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
fn brain_remove(id: String) -> Result<(), String> {
    cascade_cli::brain::remove(&turns::workspace().map_err(fail_text)?, &id).map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
fn brain_report(rebuild: Option<bool>) -> Result<String, String> {
    let workspace = turns::workspace().map_err(fail_text)?;
    if rebuild.unwrap_or(false) {
        cascade_cli::brain::build(&workspace).map_err(fail_text)?;
    }
    cascade_cli::brain::report(&workspace).map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
fn brain_ask(question: String) -> Result<String, String> {
    cascade_cli::brain::query(&turns::workspace().map_err(fail_text)?, &question, 8).map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
fn projects_list() -> Result<Vec<cascade_cli::projects::Summary>, String> {
    cascade_cli::projects::list(&turns::workspace().map_err(fail_text)?).map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
fn project_create(name: String, description: Option<String>) -> Result<cascade_cli::projects::Summary, String> {
    cascade_cli::projects::create(&turns::workspace().map_err(fail_text)?, &name, description.as_deref().unwrap_or(""))
        .map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
fn project_update(id: String, change: cascade_cli::projects::Change) -> Result<cascade_cli::projects::Summary, String> {
    cascade_cli::projects::update(&turns::workspace().map_err(fail_text)?, &id, &change).map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
fn project_remove(id: String) -> Result<(), String> {
    cascade_cli::projects::remove(&turns::workspace().map_err(fail_text)?, &id).map_err(fail_text)
}

/// Adds a knowledge file: plain text as is, documents (PDF, Word, slides, sheets, HTML) by their extracted text.
#[tauri::command(async, rename_all = "snake_case")]
fn project_add_file(
    id: String,
    name: String,
    text: Option<String>,
    data: Option<String>,
) -> Result<cascade_cli::projects::Summary, String> {
    let workspace = turns::workspace().map_err(fail_text)?;
    let text = match (text, data) {
        (Some(text), _) => text,
        (None, Some(data)) => {
            let bytes = cascade_cli::api::base64_decode(&data).map_err(fail_text)?;
            cascade_cli::documents::parse(&name, &bytes).map_err(fail_text)?.text()
        }
        (None, None) => return Err("the file has no content".into()),
    };
    cascade_cli::projects::add_file(&workspace, &id, &name, &text).map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
fn project_remove_file(id: String, name: String) -> Result<cascade_cli::projects::Summary, String> {
    cascade_cli::projects::remove_file(&turns::workspace().map_err(fail_text)?, &id, &name).map_err(fail_text)
}

/// Moves a chat into a project, or out of one with `project: null`.
#[tauri::command(async, rename_all = "snake_case")]
fn session_set_project(id: String, project: Option<String>) -> Result<cascade_cli::session::SessionSummary, String> {
    let workspace = turns::workspace().map_err(fail_text)?;
    if let Some(p) = &project {
        cascade_cli::projects::get(&workspace, p).map_err(fail_text)?;
    }
    let updated = cascade_cli::session::update(&workspace, &id, |s| s.project = project.clone()).map_err(fail_text)?;
    Ok(cascade_cli::session::SessionSummary::from(&updated))
}

/// The notes of a project's own memory.
#[tauri::command(async, rename_all = "snake_case")]
fn project_notes(id: String) -> Result<Vec<cascade_cli::brain::Note>, String> {
    let workspace = turns::workspace().map_err(fail_text)?;
    cascade_cli::brain::list(&cascade_cli::projects::memory_root(&workspace, &id)).map_err(fail_text)
}

fn fail_text(e: anyhow::Error) -> String {
    format!("{e:#}")
}

#[tauri::command(async, rename_all = "snake_case")]
fn remote_list() -> Result<Vec<cascade_cli::remote::Host>, String> {
    cascade_cli::remote::list(&turns::workspace().map_err(fail_text)?).map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
async fn remote_scan(address: String, port: u16) -> Result<Vec<cascade_cli::remote::ScannedKey>, String> {
    cascade_cli::remote::scan(&address, port).await.map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
async fn remote_add(host: cascade_cli::remote::Host) -> Result<Vec<cascade_cli::remote::Host>, String> {
    cascade_cli::remote::add(&turns::workspace().map_err(fail_text)?, host).await.map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
fn remote_remove(name: String) -> Result<Vec<cascade_cli::remote::Host>, String> {
    cascade_cli::remote::remove(&turns::workspace().map_err(fail_text)?, &name).map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
async fn remote_run(
    name: String,
    argv: Vec<String>,
    seconds: Option<u64>,
) -> Result<cascade_cli::remote::Outcome, String> {
    let workspace = turns::workspace().map_err(fail_text)?;
    cascade_cli::network::firewall::within(
        cascade_cli::network::firewall::Part::Commands,
        cascade_cli::remote::run(&workspace, &name, &argv, None, seconds.unwrap_or(120)),
    )
    .await
    .map_err(fail_text)
}

#[tauri::command(async, rename_all = "snake_case")]
async fn voice_native(
    session_id: Option<String>,
    model: String,
    mode: String,
    audio: String,
    voice: Option<String>,
) -> Result<turns::NativeVoice, String> {
    turns::voice_native(session_id, model, mode, audio, voice).await
}

#[tauri::command(async, rename_all = "snake_case")]
fn session_events(session_id: String, from: u64) -> Result<Vec<session::events::Event>, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    session::events::read(&workspace, &session_id, from, 2000).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn search_history(query: String) -> Result<Vec<session::events::Hit>, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    session::events::search(&workspace, &query, 50).map_err(|e| format!("{e:#}"))
}

#[tauri::command(rename_all = "snake_case")]
async fn open_window(app: tauri::AppHandle) -> Result<(), String> {
    let label = format!(
        "cascade-{}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
    );
    tauri::WebviewWindowBuilder::new(&app, label, tauri::WebviewUrl::App("index.html".into()))
        .title("Cascade")
        .inner_size(1440.0, 920.0)
        .min_inner_size(1100.0, 700.0)
        .decorations(false)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
fn cancel_turn(turn_id: String) -> bool {
    turns::cancel(&turn_id)
}

#[tauri::command(rename_all = "snake_case")]
fn answer_tool(
    app: tauri::AppHandle,
    turn_id: String,
    session_id: String,
    approval_id: String,
    allow: bool,
) -> Result<(), String> {
    turns::answer(app, turn_id, session_id, approval_id, allow)
}

#[tauri::command(async, rename_all = "snake_case")]
fn set_network(mode: String, domains: Vec<String>) -> Result<(), String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    let selected = network::Mode::parse(&mode).map_err(|e| e.to_string())?;
    network::update(&workspace, selected, domains).map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn import_plugin(path: String) -> Result<String, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    extensions::install_local(&workspace, &PathBuf::from(path))
        .map_err(|e| e.to_string())
        .map(|p| p.display().to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn import_skill(path: String) -> Result<String, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    skills::install_local(&workspace, &PathBuf::from(path)).map_err(|e| e.to_string()).map(|p| p.display().to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn set_provider(
    id: String,
    kind: String,
    base_url: String,
    api_key_env: Option<String>,
    model_name: Option<String>,
) -> Result<(), String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    let kind = api::ProviderKind::parse(&kind).map_err(|e| e.to_string())?;
    let input = api::ProviderInput { id, kind, base_url, api_key_env, default_model: model_name };
    api::upsert(&workspace, input, true).map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
fn set_provider_active(id: String) -> Result<(), String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    api::set_active(&workspace, &id).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
async fn install_model(url: String, filename: Option<String>, sha256: Option<String>) -> Result<String, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    let path =
        model::install(&workspace, &url, filename.as_deref(), sha256.as_deref()).await.map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[derive(Serialize)]
struct FlowSummary {
    name: String,
    description: String,
    nodes: usize,
    trigger: String,
    capabilities: Vec<flow::Capability>,
    error: Option<String>,
}

#[tauri::command(async, rename_all = "snake_case")]
fn list_flows() -> Result<Vec<FlowSummary>, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (name, loaded) in flow::list(&workspace) {
        out.push(match loaded {
            Ok(value) => FlowSummary {
                name,
                description: value.description.clone(),
                nodes: value.nodes.len(),
                trigger: format!("{:?}", value.trigger.kind).to_lowercase(),
                capabilities: flow::capabilities(&value),
                error: None,
            },
            Err(error) => FlowSummary {
                name,
                description: String::new(),
                nodes: 0,
                trigger: "invalid".to_string(),
                capabilities: Vec::new(),
                error: Some(format!("{error:#}")),
            },
        });
    }
    Ok(out)
}

#[tauri::command(async, rename_all = "snake_case")]
fn load_flow(name: String) -> Result<flow::Flow, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    flow::load(&workspace, &name).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
fn save_flow(value: flow::Flow) -> Result<flow::Flow, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    flow::save(&workspace, &value).map_err(|e| format!("{e:#}"))?;
    Ok(value)
}

#[tauri::command(async, rename_all = "snake_case")]
fn delete_flow(name: String) -> Result<(), String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    flow::remove(&workspace, &name).map_err(|e| format!("{e:#}"))
}

#[derive(Serialize)]
struct FlowCheck {
    id: String,
    kind: String,
    allowed: bool,
    reason: Option<String>,
}

#[tauri::command(async, rename_all = "snake_case")]
fn check_flow(name: String) -> Result<Vec<FlowCheck>, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    let loaded = flow::load(&workspace, &name).map_err(|e| format!("{e:#}"))?;
    let context = exec::RunContext::new(&workspace, &loaded, None).map_err(|e| format!("{e:#}"))?;
    let order = flow::order(&loaded).map_err(|e| format!("{e:#}"))?;
    Ok(order
        .into_iter()
        .map(|position| {
            let node = &loaded.nodes[position];
            match exec::authorize(&node.kind, &context) {
                Ok(()) => FlowCheck { id: node.id.clone(), kind: node.kind.clone(), allowed: true, reason: None },
                Err(error) => FlowCheck {
                    id: node.id.clone(),
                    kind: node.kind.clone(),
                    allowed: false,
                    reason: Some(format!("{error:#}")),
                },
            }
        })
        .collect())
}

#[tauri::command(rename_all = "snake_case")]
async fn run_flow(name: String, input: Option<String>) -> Result<flow::FlowRun, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    let loaded = flow::load(&workspace, &name).map_err(|e| format!("{e:#}"))?;
    let run = exec::run(&workspace, &loaded, input.as_deref()).await.map_err(|e| format!("{e:#}"))?;
    flow::save_run(&workspace, &run).map_err(|e| format!("{e:#}"))?;
    Ok(run)
}

#[tauri::command(async, rename_all = "snake_case")]
fn flow_runs(limit: usize) -> Result<Vec<flow::FlowRun>, String> {
    let workspace = workspace().map_err(|e| e.to_string())?;
    flow::runs(&workspace, limit.clamp(1, 100)).map_err(|e| format!("{e:#}"))
}

/// A folder the user picks. Android and iOS let apps open files, not folders, so there it is always none.
pub(crate) fn pick_folder<R: tauri::Runtime>(
    picker: tauri_plugin_dialog::FileDialogBuilder<R>,
) -> Option<tauri_plugin_dialog::FilePath> {
    #[cfg(desktop)]
    return picker.blocking_pick_folder();
    #[cfg(mobile)]
    {
        let _ = picker;
        None
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Settings → Appearance → Rendering: Native draws the window with Nrl and no web view; if that cannot start,
    // the web view opens as usual.
    #[cfg(desktop)]
    if cascade_native::requested() {
        match cascade_native::run() {
            Ok(()) => return,
            Err(e) => eprintln!("native rendering could not start, using the web view: {e}"),
        }
    }
    // Rendering on LwLaF (the system webview in Nrl's window) when the frontend is installed beside the program in
    // `ui/`. Until then the Tauri web view below draws the window.
    #[cfg(desktop)]
    if let Some(frontend) = host::installed() {
        match host::run(frontend) {
            Ok(code) => std::process::exit(code),
            Err(e) => eprintln!("LwLaF could not start, using the Tauri web view: {e}"),
        }
    }
    let context = tauri::generate_context!();
    cascade_cli::hosts::install();
    let builder = tauri::Builder::default();
    // One running copy on a desktop (a second launch hands its arguments over); phones run one copy anyway.
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            models::open_from_args(argv.iter().skip(1).cloned().collect());
            deeplink::handle(app, argv.into_iter().skip(1));
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .extend(embedded::mount);
    let _ = builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol(gallery::SCHEME, |context, request, responder| {
            gallery::protocol(context.webview_label(), request, responder)
        })
        .register_asynchronous_uri_scheme_protocol(viewers::ARTIFACT, |context, request, responder| {
            viewers::artifact(context.webview_label(), request, responder)
        })
        .register_asynchronous_uri_scheme_protocol(viewers::DOCUMENT, |context, request, responder| {
            viewers::document(context.webview_label(), request, responder)
        })
        .register_asynchronous_uri_scheme_protocol(wallet::SCHEME, |context, request, responder| {
            wallet::protocol(context.app_handle().clone(), context.webview_label(), request, responder)
        })
        .register_asynchronous_uri_scheme_protocol(search::SCHEME, |context, request, responder| {
            search::protocol(context.app_handle().clone(), context.webview_label(), request, responder)
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            wallet::wallet_summary,
            wallet::wallet_create,
            wallet::wallet_import,
            wallet::wallet_remove,
            wallet::wallet_set_chain,
            wallet::wallet_disconnect,
            wallet::wallet_pending,
            wallet::wallet_decide,
            components::set_components,
            gallery::save_text,
            save_config,
            new_session,
            load_session,
            list_sessions,
            rename_session,
            pin_session,
            pin_message,
            fork_session,
            fork_session_from,
            archive_session,
            list_archived_sessions,
            session_markdown,
            delete_session,
            delete_all_sessions,
            export_sessions,
            get_mode_instructions,
            set_mode_instructions,
            set_provider,
            set_provider_active,
            set_network,
            import_plugin,
            import_skill,
            install_model,
            memories::memory_state,
            memories::memory_settings,
            memories::memory_add,
            memories::memory_edit,
            memories::memory_delete,
            memories::import_data,
            models::provider_states,
            models::save_provider,
            models::provider_key,
            models::remove_provider,
            models::provider_models,
            models::hub_search,
            models::hub_files,
            models::hub_readme,
            models::hub_account,
            models::set_hub_token,
            models::hub_avatar,
            models::download_model,
            models::cancel_download,
            models::local_models,
            models::model_folders,
            models::add_model_folder,
            models::remove_model_folder,
            models::set_model_autodetect,
            models::arena_ask,
            models::model_export,
            models::data_recipe,
            models::synth_preview,
            models::synth_run,
            models::synth_stop,
            models::pick_path,
            models::launch_intent,
            send_message,
            voice_native,
            index_crawl,
            remote_list,
            remote_scan,
            remote_add,
            remote_remove,
            remote_run,
            index_stats,
            brain_notes,
            projects_list,
            project_create,
            project_update,
            project_remove,
            project_add_file,
            project_remove_file,
            session_set_project,
            project_notes,
            brain_save,
            brain_update,
            brain_remove,
            brain_report,
            brain_ask,
            index_forget,
            session_events,
            search_history,
            open_window,
            cancel_turn,
            answer_tool,
            list_flows,
            load_flow,
            save_flow,
            delete_flow,
            check_flow,
            run_flow,
            flow_runs,
            toolkit::health_status,
            toolkit::health_dismiss,
            settings::extensions_catalog,
            settings::extension_import,
            settings::plugin_remove,
            settings::mods_themes,
            settings::mods_import,
            settings::network_resolver,
            settings::commands_list,
            meshes::mesh_list,
            meshes::mesh_generate,
            meshes::mesh_operate,
            meshes::mesh_studio,
            meshes::mesh_materials,
            meshes::mesh_rename,
            meshes::mesh_repaint,
            viewers::document_open,
            appearance::set_backdrop,
            images::image_models,
            images::image_generate,
            images::image_cancel,
            images::video_generate,
            images::video_story,
            images::generation_presets,
            audio::audio_models,
            audio::audio_generate,
            deeplink::deep_links,
            gallery::media_list,
            gallery::media_remove,
            gallery::media_add,
            gallery::media_create,
            gallery::media_edit,
            gallery::media_clip,
            gallery::media_film,
            gallery::media_sound,
            gallery::media_voice,
            gallery::media_tools,
            gallery::media_export,
            meshes::mesh_model,
            meshes::mesh_remove,
            meshes::mesh_export,
            meshes::mesh_pick_image,
            meshes::mesh_from_photos,
            meshes::mesh_keys,
            web::web_bookmarks,
            web::web_bookmark,
            web::web_unbookmark,
            web::web_history,
            web::web_forget,
            web::web_suggest,
            web::web_bang,
            web::web_bangs,
            web::web_suggest_learned,
            web::web_learn,
            web::web_logins,
            web::web_logins_here,
            web::web_login_save,
            web::web_login_remove,
            web::web_login_reveal,
            web::web_password_generate,
            web::web_login_fill,
            web::web_login_capture,
            web::web_import_passwords,
            web::web_import_sources,
            web::web_import_bookmarks,
            web::web_import_file,
            web::web_styles,
            web::web_style_save,
            web::web_find,
            web::web_zoom,
            web::web_reader,
            web::web_inspect,
            web::web_pick,
            web::dock_title,
            web::web_selection,
            meshes::mesh_engines,
            meshes::mesh_engine_download,
            meshes::mesh_engine_cancel,
            meshes::mesh_engine_remove,
            meshes::mesh_stop,
            meshes::mesh_set_key,
            settings::study_get,
            settings::study_grade,
            settings::study_reset,
            settings::study_remove,
            search::search_open,
            browser::frame_fit,
            settings::compact_session,
            settings::context_usage,
            toolkit::features_list,
            toolkit::feature_set,
            toolkit::features_reset,
            toolkit::stats_summary,
            toolkit::stats_clear,
            toolkit::debug_read,
            toolkit::debug_clear,
            toolkit::artifact_list,
            toolkit::artifact_get,
            toolkit::artifact_create,
            toolkit::artifact_update,
            toolkit::artifact_select,
            toolkit::artifact_rename,
            toolkit::artifact_delete,
            toolkit::skill_create,
            toolkit::skill_edit,
            toolkit::skill_remove,
            toolkit::skill_draft,
            toolkit::session_rewind,
            toolkit::changes_since,
            toolkit::security_lockdown,
            toolkit::audit_read,
            toolkit::restore_list,
            toolkit::restore_apply,
            toolkit::restore_delete,
            toolkit::auth_status,
            toolkit::auth_approve,
            toolkit::auth_revoke,
            toolkit::connectors_list,
            toolkit::connector_configure,
            toolkit::connector_enable,
            toolkit::connector_disable,
            toolkit::connector_approval,
            toolkit::connector_revoke,
            toolkit::connector_invoke,
            toolkit::connector_answer,
            toolkit::connector_undo,
            toolkit::connector_history,
            toolkit::mcp_add,
            toolkit::mcp_remove,
            toolkit::mcp_refresh,
            toolkit::mcp_sign_in,
            toolkit::mcp_sign_out,
            toolkit::routines_list,
            toolkit::lookout_inbox,
            toolkit::lookout_settings,
            toolkit::lookout_set_settings,
            toolkit::lookout_check,
            toolkit::lookout_approve,
            toolkit::lookout_dismiss,
            toolkit::tags_settings,
            toolkit::tags_set_settings,
            toolkit::tags_poll,
            toolkit::routine_create,
            toolkit::routine_draft,
            toolkit::routine_set_enabled,
            toolkit::routine_delete,
            toolkit::routine_run_now,
            toolkit::routine_runs,
            toolkit::se_search,
            toolkit::se_overview,
            toolkit::se_settings,
            toolkit::se_save_settings,
            toolkit::se_block_site,
            toolkit::se_lists,
            toolkit::se_list_enabled,
            toolkit::se_custom_rules,
            toolkit::shield_settings,
            toolkit::shield_save,
            toolkit::se_update_lists,
            toolkit::se_history,
            toolkit::se_forget,
            toolkit::maps_places,
            toolkit::maps_route,
            toolkit::maps_gpx,
            toolkit::explore_access,
            toolkit::explore_allow,
            toolkit::finance_markets,
            toolkit::finance_quote,
            toolkit::finance_search,
            toolkit::finance_watchlist,
            toolkit::finance_book,
            toolkit::finance_holding_save,
            toolkit::finance_holding_remove,
            toolkit::finance_alert_save,
            toolkit::finance_alert_remove,
            toolkit::finance_alert_fired,
            toolkit::health_search,
            toolkit::academic_search,
            toolkit::patent_search,
            toolkit::explore_overview,
            toolkit::spaces_get,
            toolkit::spaces_set,
            toolkit::maps_local_regions,
            toolkit::maps_local_remove,
            toolkit::maps_local_view,
            toolkit::maps_local_places,
            toolkit::maps_local_route,
            settings::maps_local_import,
            toolkit::lens_strip,
            toolkit::lens_reverse,
            toolkit::lens_hash,
            toolkit::document_read,
            toolkit::git_init,
            toolkit::git_clone,
            toolkit::agent_sessions,
            toolkit::agent_calls,
            toolkit::agent_forget,
            toolkit::git_status,
            toolkit::git_diff,
            toolkit::git_log,
            toolkit::git_branches,
            toolkit::git_graph,
            toolkit::minis_overview,
            toolkit::minis_pull,
            toolkit::minis_convert,
            toolkit::minis_apply,
            toolkit::minis_stop,
            toolkit::herd_list,
            toolkit::herd_detail,
            toolkit::herd_start,
            toolkit::herd_send,
            toolkit::herd_stop,
            toolkit::herd_remove,
            toolkit::git_show,
            toolkit::git_switch,
            toolkit::git_stage,
            toolkit::git_unstage,
            toolkit::git_commit,
            toolkit::git_message,
            toolkit::git_remote,
            toolkit::voice_settings,
            toolkit::voice_save,
            toolkit::voice_speak,
            toolkit::voice_transcribe,
            toolkit::voice_voices,
            toolkit::voice_builtin,
            toolkit::voice_chime,
            toolkit::gateway_keys,
            toolkit::gateway_create_key,
            toolkit::gateway_update_key,
            toolkit::gateway_revoke,
            toolkit::gateway_delete,
            toolkit::gateway_forget_client,
            toolkit::gateway_billing,
            toolkit::gateway_routers,
            toolkit::gateway_set_routers,
            toolkit::gateway_set_billing,
            toolkit::gateway_totals,
            toolkit::gateway_start,
            toolkit::coding_agents,
            toolkit::coding_agent_open,
            toolkit::terminal_open,
            terminal::pty_open,
            terminal::pty_write,
            terminal::pty_resize,
            terminal::pty_close,
            toolkit::window_buttons,
            toolkit::editor_status,
            toolkit::editor_open,
            toolkit::ide_open,
            toolkit::gateway_exposure,
            toolkit::tunnel_open,
            toolkit::tunnel_close,
            toolkit::video_watch,
            toolkit::video_zoom,
            toolkit::sandbox_status,
            toolkit::system_monitor,
            toolkit::model_reasoning,
            toolkit::sandbox_set,
            toolkit::gateway_stop,
            toolkit::gateway_status,
            toolkit::gateway_traffic,
            toolkit::loaded_models,
            toolkit::unload_model,
            toolkit::gateway_pending,
            toolkit::gateway_answer,
            toolkit::notebooks_list,
            toolkit::notebook_create,
            toolkit::notebook_get,
            toolkit::notebook_rename,
            toolkit::notebook_delete,
            toolkit::notebook_add_document,
            toolkit::notebook_add_web,
            toolkit::notebook_add_text,
            toolkit::notebook_add_chat,
            toolkit::notebook_source,
            toolkit::notebook_source_text,
            toolkit::notebook_ask,
            toolkit::notebook_generate,
            toolkit::notebook_audio,
            toolkit::notebook_note,
            toolkit::mcp_set_limits,
            toolkit::firewall_set,
            toolkit::firewall_get,
            toolkit::firewall_log,
            toolkit::firewall_clear_log,
            training::train_lora,
            training::train_create,
            training::train_arch,
            training::train_bases,
            training::train_base,
            training::train_base_run,
            training::train_agent,
            training::train_distill,
            toolkit::health_data,
            toolkit::health_import,
            toolkit::health_forget,
            toolkit::finance_paper_create,
            toolkit::finance_paper_remove,
            toolkit::finance_paper_order,
            toolkit::finance_paper_value,
            toolkit::finance_binance,
            training::train_cancel,
            training::train_estimate,
            training::train_merge,
            training::train_apply,
            toolkit::mods_list,
            toolkit::mods_install,
            toolkit::mods_remove,
            toolkit::mods_set,
            toolkit::mods_theme,
            toolkit::mods_template,
            toolkit::scrapbox_list,
            toolkit::ideas_list,
            toolkit::scrapbox_page,
            toolkit::scrapbox_put,
            toolkit::scrapbox_rename,
            toolkit::scrapbox_delete,
            toolkit::scrapbox_pin,
            toolkit::scrapbox_search,
            toolkit::media_chart,
            toolkit::media_image,
            toolkit::media_audio,
            toolkit::media_video,
            toolkit::browser_check,
            toolkit::graph_status,
            toolkit::graph_find,
            toolkit::graph_api,
            toolkit::graph_trace,
            toolkit::graph_grep,
            toolkit::graph_map,
            toolkit::graph_impact,
            toolkit::graph_view,
            toolkit::graph_summarize,
            toolkit::graph_clear,
            toolkit::mcp_presets,
            toolkit::mcp_add_preset,
            toolkit::mcp_preset_icon,
            browser::browser_open,
            browser::browser_download,
            webext::webext_list,
            webext::webext_add,
            webext::webext_toggle,
            webext::webext_remove,
            updates::update_settings,
            updates::update_save,
            updates::update_check,
            updates::update_install,
            updates::update_versions,
            updates::update_rollback,
            speech::voice_read,
            speech::voice_played,
            speech::voice_stop,
            speech::voice_interrupt,
            dock::dock_open,
            dock::dock_place,
            dock::dock_go,
            dock::dock_state,
            dock::dock_close
        ])
        .setup(|app| {
            // Phones give each app one private folder; Cascade's workspace lives there.
            #[cfg(mobile)]
            if std::env::var_os("CASCADE_WORKSPACE").is_none() {
                use tauri::Manager;
                if let Ok(dir) = app.path().app_data_dir() {
                    let _ = std::fs::create_dir_all(&dir);
                    // Set once, first thing in setup, before the app starts its own worker threads.
                    unsafe { std::env::set_var("CASCADE_WORKSPACE", &dir) };
                }
            }
            // Turns a crash or kill cut short get their wrap-up note in the project memory.
            //
            // Note:
            //
            // The maps bundled with the app are ready without an import.
            if let Ok(workspace) = turns::workspace() {
                std::thread::spawn(move || cascade_cli::wrapup::recover(&workspace));
            }
            {
                use tauri::Manager;
                if let (Ok(workspace), Ok(resources)) = (turns::workspace(), app.path().resource_dir()) {
                    std::thread::spawn(move || {
                        if let Err(e) = cascade_cli::osm::seed(&workspace, &resources.join("maps")) {
                            eprintln!("bundled maps: {e:#}");
                        }
                    });
                }
            }
            updates::manage(app);
            toolkit::setup(app.handle());
            pilot::install(app.handle());
            updates::check_on_launch(app.handle());
            tray::install(app)?;
            components::start_hidden(app);
            appearance::restore(app);
            models::open_from_args(std::env::args().skip(1).collect());
            deeplink::install(app);
            // Content on disk gets a fresh random data key every time Cascade opens (and again on exit).
            std::thread::spawn(|| {
                if let Ok(ws) = workspace()
                    && cascade_cli::vault::at_rest::init(&ws).is_ok()
                {
                    let _ = cascade_cli::vault::at_rest::rotate();
                }
            });
            Ok(())
        })
        .on_window_event(tray::on_window_event)
        .build(context)
        .expect("error while running Cascade Desktop")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                toolkit::shutdown(app);
                #[cfg(desktop)]
                embedded::shutdown();
                if let Ok(ws) = workspace() {
                    cascade_cli::memory::neural::flush(&ws);
                }
                let _ = cascade_cli::vault::at_rest::rotate();
            }
        });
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
        .command("bootstrap", |_args, _app| host::reply(bootstrap()))
        .command("save_config", |args, _app| {
            host::reply(save_config(
                host::arg::<config::CascadeConfig>(&args, "config_value")?,
                host::arg::<Option<bool>>(&args, "confirm_bypass")?,
            ))
        })
        .command("new_session", |args, _app| {
            host::reply(new_session(host::arg::<String>(&args, "mode")?, host::arg::<Option<String>>(&args, "model")?))
        })
        .command("load_session", |args, _app| host::reply(load_session(host::arg::<String>(&args, "id")?)))
        .command("list_sessions", |_args, _app| host::reply(list_sessions()))
        .command("rename_session", |args, _app| {
            host::reply(rename_session(host::arg::<String>(&args, "id")?, host::arg::<String>(&args, "title")?))
        })
        .command("pin_session", |args, _app| {
            host::reply(pin_session(host::arg::<String>(&args, "id")?, host::arg::<bool>(&args, "pinned")?))
        })
        .command("pin_message", |args, _app| {
            host::reply(pin_message(
                host::arg::<String>(&args, "id")?,
                host::arg::<usize>(&args, "index")?,
                host::arg::<Option<String>>(&args, "kind")?,
                host::arg::<Option<String>>(&args, "title")?,
            ))
        })
        .command("fork_session", |args, _app| {
            host::reply(fork_session(host::arg::<String>(&args, "id")?, host::arg::<Option<String>>(&args, "mode")?))
        })
        .command("fork_session_from", |args, _app| {
            host::reply(fork_session_from(host::arg::<String>(&args, "id")?, host::arg::<usize>(&args, "shown")?))
        })
        .command("archive_session", |args, _app| {
            host::reply(archive_session(host::arg::<String>(&args, "id")?, host::arg::<bool>(&args, "archived")?))
        })
        .command("list_archived_sessions", |_args, _app| host::reply(list_archived_sessions()))
        .command("session_markdown", |args, _app| host::reply(session_markdown(host::arg::<String>(&args, "id")?)))
        .command("delete_session", |args, _app| host::reply(delete_session(host::arg::<String>(&args, "id")?)))
        .command("delete_all_sessions", |_args, _app| host::reply(delete_all_sessions()))
        .command("export_sessions", |_args, _app| host::reply(export_sessions()))
        .command("get_mode_instructions", |args, _app| {
            host::reply(get_mode_instructions(host::arg::<String>(&args, "mode")?))
        })
        .command("set_mode_instructions", |args, _app| {
            host::reply(set_mode_instructions(
                host::arg::<String>(&args, "mode")?,
                host::arg::<String>(&args, "instructions")?,
            ))
        })
        .command("index_crawl", |args, _app| {
            host::reply(host::block_on(index_crawl(
                host::arg::<Vec<String>>(&args, "urls")?,
                host::arg::<Option<usize>>(&args, "pages")?,
                host::arg::<Option<usize>>(&args, "depth")?,
            )))
        })
        .command("index_stats", |_args, _app| host::reply(index_stats()))
        .command("index_forget", |args, _app| host::reply(index_forget(host::arg::<String>(&args, "host")?)))
        .command("brain_notes", |_args, _app| host::reply(brain_notes()))
        .command("brain_save", |args, _app| {
            host::reply(brain_save(
                host::arg::<String>(&args, "kind")?,
                host::arg::<String>(&args, "title")?,
                host::arg::<String>(&args, "body")?,
                host::arg::<Option<Vec<String>>>(&args, "links")?,
                host::arg::<Option<bool>>(&args, "pinned")?,
            ))
        })
        .command("brain_update", |args, _app| {
            host::reply(brain_update(
                host::arg::<String>(&args, "id")?,
                host::arg::<cascade_cli::brain::Change>(&args, "change")?,
            ))
        })
        .command("brain_remove", |args, _app| host::reply(brain_remove(host::arg::<String>(&args, "id")?)))
        .command("brain_report", |args, _app| host::reply(brain_report(host::arg::<Option<bool>>(&args, "rebuild")?)))
        .command("brain_ask", |args, _app| host::reply(brain_ask(host::arg::<String>(&args, "question")?)))
        .command("projects_list", |_args, _app| host::reply(projects_list()))
        .command("project_create", |args, _app| {
            host::reply(project_create(
                host::arg::<String>(&args, "name")?,
                host::arg::<Option<String>>(&args, "description")?,
            ))
        })
        .command("project_update", |args, _app| {
            host::reply(project_update(
                host::arg::<String>(&args, "id")?,
                host::arg::<cascade_cli::projects::Change>(&args, "change")?,
            ))
        })
        .command("project_remove", |args, _app| host::reply(project_remove(host::arg::<String>(&args, "id")?)))
        .command("project_add_file", |args, _app| {
            host::reply(project_add_file(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "name")?,
                host::arg::<Option<String>>(&args, "text")?,
                host::arg::<Option<String>>(&args, "data")?,
            ))
        })
        .command("project_remove_file", |args, _app| {
            host::reply(project_remove_file(host::arg::<String>(&args, "id")?, host::arg::<String>(&args, "name")?))
        })
        .command("session_set_project", |args, _app| {
            host::reply(session_set_project(
                host::arg::<String>(&args, "id")?,
                host::arg::<Option<String>>(&args, "project")?,
            ))
        })
        .command("project_notes", |args, _app| host::reply(project_notes(host::arg::<String>(&args, "id")?)))
        .command("remote_list", |_args, _app| host::reply(remote_list()))
        .command("remote_scan", |args, _app| {
            host::reply(host::block_on(remote_scan(
                host::arg::<String>(&args, "address")?,
                host::arg::<u16>(&args, "port")?,
            )))
        })
        .command("remote_add", |args, _app| {
            host::reply(host::block_on(remote_add(host::arg::<cascade_cli::remote::Host>(&args, "host")?)))
        })
        .command("remote_remove", |args, _app| host::reply(remote_remove(host::arg::<String>(&args, "name")?)))
        .command("remote_run", |args, _app| {
            host::reply(host::block_on(remote_run(
                host::arg::<String>(&args, "name")?,
                host::arg::<Vec<String>>(&args, "argv")?,
                host::arg::<Option<u64>>(&args, "seconds")?,
            )))
        })
        .command("voice_native", |args, _app| {
            host::reply(host::block_on(voice_native(
                host::arg::<Option<String>>(&args, "session_id")?,
                host::arg::<String>(&args, "model")?,
                host::arg::<String>(&args, "mode")?,
                host::arg::<String>(&args, "audio")?,
                host::arg::<Option<String>>(&args, "voice")?,
            )))
        })
        .command("session_events", |args, _app| {
            host::reply(session_events(host::arg::<String>(&args, "session_id")?, host::arg::<u64>(&args, "from")?))
        })
        .command("search_history", |args, _app| host::reply(search_history(host::arg::<String>(&args, "query")?)))
        .command("cancel_turn", |args, _app| host::json(cancel_turn(host::arg::<String>(&args, "turn_id")?)))
        .command("set_network", |args, _app| {
            host::reply(set_network(host::arg::<String>(&args, "mode")?, host::arg::<Vec<String>>(&args, "domains")?))
        })
        .command("import_plugin", |args, _app| host::reply(import_plugin(host::arg::<String>(&args, "path")?)))
        .command("import_skill", |args, _app| host::reply(import_skill(host::arg::<String>(&args, "path")?)))
        .command("set_provider", |args, _app| {
            host::reply(set_provider(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "kind")?,
                host::arg::<String>(&args, "base_url")?,
                host::arg::<Option<String>>(&args, "api_key_env")?,
                host::arg::<Option<String>>(&args, "model_name")?,
            ))
        })
        .command("set_provider_active", |args, _app| {
            host::reply(set_provider_active(host::arg::<String>(&args, "id")?))
        })
        .command("install_model", |args, _app| {
            host::reply(host::block_on(install_model(
                host::arg::<String>(&args, "url")?,
                host::arg::<Option<String>>(&args, "filename")?,
                host::arg::<Option<String>>(&args, "sha256")?,
            )))
        })
        .command("list_flows", |_args, _app| host::reply(list_flows()))
        .command("load_flow", |args, _app| host::reply(load_flow(host::arg::<String>(&args, "name")?)))
        .command("save_flow", |args, _app| host::reply(save_flow(host::arg::<flow::Flow>(&args, "value")?)))
        .command("delete_flow", |args, _app| host::reply(delete_flow(host::arg::<String>(&args, "name")?)))
        .command("check_flow", |args, _app| host::reply(check_flow(host::arg::<String>(&args, "name")?)))
        .command("run_flow", |args, _app| {
            host::reply(host::block_on(run_flow(
                host::arg::<String>(&args, "name")?,
                host::arg::<Option<String>>(&args, "input")?,
            )))
        })
        .command("flow_runs", |args, _app| host::reply(flow_runs(host::arg::<usize>(&args, "limit")?)))
}
