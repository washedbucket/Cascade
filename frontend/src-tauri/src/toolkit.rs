//! Commands for the tool screens: health, feature switches, statistics, the debug log, the API gateway and remote
//! access, connectors and MCP servers, routines, sandbox, system monitor, video understanding and the rest of the
//! toolkit.

use cascade_cli::{
    api, artifacts, changes, codegraph, connectors, debug, documents, features, gateway, git, health, media, mods,
    notebooks, routines, scrapbox, se, security, session, skills, stats, voice,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

type Answer<T> = Result<T, String>;

fn ws() -> Answer<PathBuf> {
    crate::turns::workspace().map_err(|e| format!("{e:#}"))
}

fn repo() -> Answer<PathBuf> {
    Ok(cascade_native::repo_dir(&ws()?))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_init() -> Answer<()> {
    cascade_native::init_repo(&ws()?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_clone(url: String, token: String) -> Answer<()> {
    let workspace = ws()?;
    tauri::async_runtime::spawn_blocking(move || cascade_native::clone_repo(&workspace, &url, &token).map(|_| ()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command(rename_all = "snake_case")]
pub fn agent_sessions() -> serde_json::Value {
    cascade_native::agent_sessions()
}

#[tauri::command(rename_all = "snake_case")]
pub fn agent_calls(id: String) -> serde_json::Value {
    cascade_native::agent_calls(&id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn agent_forget() {
    cascade_native::agent_forget();
}

fn fail(error: anyhow::Error) -> String {
    format!("{error:#}")
}

fn inside(workspace: &Path, path: &str) -> Answer<PathBuf> {
    let candidate = Path::new(path);
    let full = if candidate.is_absolute() { candidate.to_path_buf() } else { workspace.join(candidate) };
    let canonical = std::fs::canonicalize(&full).map_err(|e| format!("{path}: {e}"))?;
    let root = std::fs::canonicalize(workspace).map_err(|e| e.to_string())?;
    if !canonical.starts_with(&root) {
        return Err(format!("{path} is outside the workspace"));
    }
    if security::guard::sensitive_path(&canonical).is_some() {
        return Err(format!("{path} looks like it holds secrets, so Cascade does not open it"));
    }
    Ok(canonical)
}

#[derive(Default)]
pub struct Toolkit {
    routines: Mutex<Option<routines::runtime::Runtime>>,
    gateway: Mutex<Option<(Arc<gateway::Gateway>, tokio::sync::oneshot::Sender<()>)>>,
    watcher: Mutex<Option<cascade_cli::reload::Watcher>>,
    unclean: Mutex<Option<health::UncleanExit>>,
}

pub fn setup(app: &AppHandle) {
    let Ok(workspace) = crate::turns::workspace() else { return };
    health::install(&workspace);
    mods::activate(&workspace);
    let unclean = health::start(&workspace).ok().flatten();
    app.manage(Toolkit::default());
    *app.state::<Toolkit>().unclean.lock().unwrap_or_else(|e| e.into_inner()) = unclean;
    // The settings watcher and scheduled routines are not needed to show the first window, so they start beside it.
    let app = app.clone();
    let _ = std::thread::Builder::new().name("cascade-services".into()).spawn(move || {
        let state = app.state::<Toolkit>();
        let emitter = app.clone();
        if let Ok(watcher) = cascade_cli::reload::watch(
            &workspace,
            Arc::new(move |areas| {
                let _ = emitter.emit("toolkit://reload", areas);
            }),
        ) {
            *state.watcher.lock().unwrap_or_else(|e| e.into_inner()) = Some(watcher);
        }
        if features::enabled(&workspace, "automation.routines") {
            let emitter = app.clone();
            let notifier: routines::Notifier = Arc::new(move |notice| {
                let _ = emitter.emit("toolkit://notice", notice);
            });
            let started =
                tauri::async_runtime::block_on(async { routines::runtime::Runtime::start(&workspace, Some(notifier)) });
            *state.routines.lock().unwrap_or_else(|e| e.into_inner()) = Some(started);
        }
    });
}

pub fn shutdown(app: &AppHandle) {
    if let Ok(workspace) = crate::turns::workspace() {
        health::stop(&workspace);
    }
    if let Some(state) = app.try_state::<Toolkit>() {
        if let Some(runtime) = state.routines.lock().unwrap_or_else(|e| e.into_inner()).take() {
            runtime.stop();
        }
        if let Some((_, stop)) = state.gateway.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = stop.send(());
        }
    }
}

#[derive(Serialize)]
pub struct Health {
    status: health::Status,
    unclean: Option<health::UncleanExit>,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn health_status(state: State<'_, Toolkit>) -> Answer<Health> {
    let workspace = ws()?;
    Ok(Health {
        status: health::status(&workspace),
        unclean: state.unclean.lock().unwrap_or_else(|e| e.into_inner()).clone(),
    })
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn health_dismiss(state: State<'_, Toolkit>) -> Answer<()> {
    health::clear_panic(&ws()?);
    *state.unclean.lock().unwrap_or_else(|e| e.into_inner()) = None;
    Ok(())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn features_list() -> Answer<Vec<features::Entry>> {
    Ok(features::list(&ws()?))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn feature_set(app: AppHandle, id: String, on: bool) -> Answer<Vec<features::Entry>> {
    let workspace = ws()?;
    features::set(&workspace, &id, on).map_err(fail)?;
    if id.starts_with("developer.") || id.starts_with("mod.") {
        mods::activate(&workspace);
    }
    if id == "automation.routines" {
        let state = app.state::<Toolkit>();
        let mut slot = state.routines.lock().unwrap_or_else(|e| e.into_inner());
        match (on, slot.take()) {
            (false, Some(runtime)) => runtime.stop(),
            (true, None) => {
                let emitter = app.clone();
                let notifier: routines::Notifier = Arc::new(move |notice| {
                    let _ = emitter.emit("toolkit://notice", notice);
                });
                *slot = Some(routines::runtime::Runtime::start(&workspace, Some(notifier)));
            }
            (_, existing) => *slot = existing,
        }
    }
    if id == "gateway"
        && !on
        && let Some((_, stop)) = app.state::<Toolkit>().gateway.lock().unwrap_or_else(|e| e.into_inner()).take()
    {
        let _ = stop.send(());
    }
    Ok(features::list(&workspace))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn features_reset() -> Answer<Vec<features::Entry>> {
    let workspace = ws()?;
    features::reset(&workspace).map_err(fail)?;
    Ok(features::list(&workspace))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn stats_summary(days: Option<i64>) -> Answer<stats::Summary> {
    stats::summary(&ws()?, days).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn stats_clear() -> Answer<()> {
    stats::clear(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn debug_read(lines: usize) -> Answer<Vec<String>> {
    Ok(debug::read(&ws()?, lines.clamp(1, 5000)))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn debug_clear() -> Answer<()> {
    debug::clear(&ws()?).map_err(fail)
}

#[derive(Serialize)]
pub struct ArtifactView {
    artifact: artifacts::Artifact,
    content: String,
    viewer: String,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn artifact_list(chat: Option<String>) -> Answer<Vec<artifacts::Artifact>> {
    artifacts::list(&ws()?, chat.as_deref()).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn artifact_get(id: String, version: Option<u32>) -> Answer<ArtifactView> {
    let workspace = ws()?;
    let artifact = artifacts::get(&workspace, &id).map_err(fail)?;
    let content = artifacts::content(&workspace, &id, version).map_err(fail)?;
    let viewer = artifacts::viewer_document(&artifact, &content);
    Ok(ArtifactView { artifact, content, viewer })
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn artifact_create(
    chat: Option<String>,
    title: String,
    kind: artifacts::Kind,
    language: Option<String>,
    content: String,
) -> Answer<artifacts::Artifact> {
    features::require(&ws()?, "tool.artifacts").map_err(fail)?;
    artifacts::create(&ws()?, chat.as_deref(), &title, kind, language.as_deref(), &content).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn artifact_update(id: String, content: String, note: String) -> Answer<artifacts::Artifact> {
    artifacts::update(&ws()?, &id, &content, &note).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn artifact_select(id: String, version: u32) -> Answer<artifacts::Artifact> {
    artifacts::select_version(&ws()?, &id, version).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn artifact_rename(id: String, title: String) -> Answer<artifacts::Artifact> {
    artifacts::rename(&ws()?, &id, &title).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn artifact_delete(id: String) -> Answer<()> {
    artifacts::delete(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn skill_create(skill: skills::Skill, model: Option<String>) -> Answer<String> {
    let workspace = ws()?;
    let screening = skills::Screening::for_model(&workspace, model.as_deref());
    skills::create(&workspace, skill, screening).map(|p| p.display().to_string()).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn skill_edit(
    name: String,
    instructions: String,
    description: Option<String>,
    model: Option<String>,
) -> Answer<skills::Skill> {
    let workspace = ws()?;
    let screening = skills::Screening::for_model(&workspace, model.as_deref());
    skills::edit(&workspace, &name, &instructions, description.as_deref(), screening).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn skill_remove(name: String) -> Answer<()> {
    skills::remove(&ws()?, &name).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn skill_draft(request: String, model: Option<String>) -> Answer<skills::Skill> {
    let workspace = ws()?;
    let reference = match model {
        Some(m) => m,
        None => cascade_cli::model::adapter::default_reference(&workspace).map_err(fail)?,
    };
    skills::draft(&workspace, &reference, &request).await.map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn session_rewind(id: String, index: usize, restore_files: bool) -> Answer<session::Rewound> {
    session::rewind(&ws()?, &id, index, restore_files).map_err(fail)
}

#[derive(Serialize)]
pub struct Changes {
    files: Vec<changes::FileChange>,
    summary: changes::Summary,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn changes_since(restore_point: String) -> Answer<Changes> {
    let files = changes::since(&ws()?, &restore_point).map_err(fail)?;
    let summary = changes::summarize(&files);
    Ok(Changes { files, summary })
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn security_lockdown(on: bool) -> Answer<bool> {
    let workspace = ws()?;
    security::guard::set_lockdown(&workspace, on).map_err(fail)?;
    Ok(security::guard::lockdown(&workspace))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn audit_read(limit: usize) -> Answer<Vec<security::audit::Entry>> {
    security::audit::read(&ws()?, limit.clamp(1, 2000)).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn restore_list() -> Answer<Vec<security::restore::Point>> {
    security::restore::list(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn restore_apply(id: String) -> Answer<security::restore::Restored> {
    security::restore::restore(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn restore_delete(id: String) -> Answer<()> {
    security::restore::delete(&ws()?, &id).map_err(fail)
}

#[derive(Serialize)]
pub struct AuthStatus {
    file: Option<security::authfile::AuthFile>,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn auth_status() -> Answer<AuthStatus> {
    Ok(AuthStatus { file: security::authfile::load(&ws()?) })
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn auth_approve(fingerprint: String) -> Answer<AuthStatus> {
    let workspace = ws()?;
    security::authfile::approve(&workspace, &fingerprint).map_err(fail)?;
    Ok(AuthStatus { file: security::authfile::load(&workspace) })
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn auth_revoke() -> Answer<AuthStatus> {
    let workspace = ws()?;
    security::authfile::revoke(&workspace).map_err(fail)?;
    Ok(AuthStatus { file: security::authfile::load(&workspace) })
}

#[derive(Serialize)]
pub struct ConnectorView {
    status: Vec<connectors::Status>,
    servers: Vec<connectors::mcp::Server>,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn connectors_list() -> Answer<ConnectorView> {
    let workspace = ws()?;
    Ok(ConnectorView {
        status: connectors::status(&workspace).map_err(fail)?,
        servers: connectors::mcp::servers(&workspace),
    })
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn connector_configure(id: String, name: String, value: String) -> Answer<()> {
    connectors::configure(&ws()?, &id, &name, &value).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn connector_enable(id: String, abilities: Vec<String>) -> Answer<connectors::Grant> {
    connectors::enable(&ws()?, &id, &abilities).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn connector_disable(id: String) -> Answer<connectors::Grant> {
    connectors::disable(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn connector_approval(id: String, ability: String, approval: connectors::Approval) -> Answer<connectors::Grant> {
    connectors::set_approval(&ws()?, &id, &ability, approval).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn connector_revoke(id: String) -> Answer<()> {
    connectors::revoke(&ws()?, &id).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn connector_invoke(id: String, ability: String, input: Value) -> Answer<connectors::Invocation> {
    let workspace = ws()?;
    let mode = cascade_cli::config::load(&workspace)
        .map(|c| c.permissions)
        .unwrap_or(cascade_cli::config::PermissionMode::Manual);
    let session = security::guard::Session::default();
    connectors::invoke(connectors::Request {
        workspace: &workspace,
        actor: "user",
        connector: &id,
        ability: &ability,
        input,
        mode,
        session: &session,
    })
    .await
    .map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn connector_answer(approval: String, allow: bool) -> Answer<connectors::Invocation> {
    connectors::approve(&ws()?, &approval, allow).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn connector_undo(record: String) -> Answer<String> {
    connectors::undo(&ws()?, &record).await.map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn connector_history(id: Option<String>, limit: usize) -> Answer<Vec<connectors::Record>> {
    connectors::history(&ws()?, id.as_deref(), limit.clamp(1, 500)).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mcp_add(
    id: String,
    name: String,
    description: String,
    transport: connectors::mcp::Transport,
) -> Answer<connectors::mcp::Server> {
    connectors::mcp::add(&ws()?, &id, &name, &description, transport).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub fn mcp_presets() -> Vec<connectors::mcp::Preset> {
    connectors::mcp::presets().to_vec()
}

#[tauri::command(rename_all = "snake_case")]
pub async fn mcp_preset_icon(id: String) -> Answer<Option<String>> {
    connectors::mcp::preset_icon(&ws()?, &id).await.map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mcp_add_preset(id: String, address: Option<String>) -> Answer<connectors::mcp::Server> {
    connectors::mcp::add_preset(&ws()?, &id, address.as_deref()).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mcp_remove(id: String) -> Answer<()> {
    connectors::mcp::remove(&ws()?, &id).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn mcp_refresh(id: String) -> Answer<connectors::mcp::Server> {
    connectors::mcp::refresh(&ws()?, &id).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn mcp_sign_in(app: AppHandle, id: String) -> Answer<()> {
    let workspace = ws()?;
    connectors::oauth::authorize(&workspace, &id, |url| {
        let _ = app.emit("toolkit://open-url", url.to_string());
    })
    .await
    .map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mcp_sign_out(id: String) -> Answer<()> {
    connectors::oauth::disconnect(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn routines_list() -> Answer<Vec<routines::Routine>> {
    routines::list(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn routine_create(
    state: State<'_, Toolkit>,
    draft: routines::Draft,
    chat: Option<String>,
    enabled: bool,
) -> Answer<routines::Routine> {
    let created = routines::create(&ws()?, draft, chat, enabled).map_err(fail)?;
    if let Some(runtime) = state.routines.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        runtime.reload();
    }
    Ok(created)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn routine_draft(request: String, model: Option<String>) -> Answer<routines::Draft> {
    let workspace = ws()?;
    let reference = match model {
        Some(m) => m,
        None => cascade_cli::model::adapter::default_reference(&workspace).map_err(fail)?,
    };
    routines::draft_from_prompt(&workspace, &reference, &request).await.map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn routine_set_enabled(state: State<'_, Toolkit>, id: String, enabled: bool) -> Answer<routines::Routine> {
    let changed = routines::set_enabled(&ws()?, &id, enabled).map_err(fail)?;
    if let Some(runtime) = state.routines.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        runtime.reload();
    }
    Ok(changed)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn routine_delete(state: State<'_, Toolkit>, id: String) -> Answer<()> {
    routines::delete(&ws()?, &id).map_err(fail)?;
    if let Some(runtime) = state.routines.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        runtime.reload();
    }
    Ok(())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn routine_run_now(state: State<'_, Toolkit>, id: String) -> Answer<()> {
    let slot = state.routines.lock().unwrap_or_else(|e| e.into_inner());
    slot.as_ref().ok_or_else(|| "routines are turned off in the Tools panel".to_string())?.run_now(&id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn routine_runs(id: Option<String>, limit: usize) -> Answer<Vec<routines::Run>> {
    routines::runs(&ws()?, id.as_deref(), limit.clamp(1, 500)).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn lookout_inbox() -> Answer<Vec<cascade_cli::lookout::Item>> {
    cascade_cli::lookout::inbox(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn lookout_settings() -> Answer<cascade_cli::lookout::Settings> {
    cascade_cli::lookout::settings(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn lookout_set_settings(settings: cascade_cli::lookout::Settings) -> Answer<cascade_cli::lookout::Settings> {
    cascade_cli::lookout::set_settings(&ws()?, settings).map_err(fail)
}

fn notice_sender(app: &AppHandle) -> routines::Notifier {
    let emitter = app.clone();
    Arc::new(move |notice| {
        let _ = emitter.emit("toolkit://notice", notice);
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn lookout_check(app: AppHandle) -> Answer<Vec<cascade_cli::lookout::Item>> {
    cascade_cli::lookout::check(&ws()?, Some(&notice_sender(&app))).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn lookout_approve(app: AppHandle, id: String) -> Answer<cascade_cli::lookout::Item> {
    cascade_cli::lookout::approve(&ws()?, &id, Some(&notice_sender(&app))).await.map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn lookout_dismiss(id: String, done: bool) -> Answer<cascade_cli::lookout::Item> {
    cascade_cli::lookout::dismiss(&ws()?, &id, done).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn tags_settings() -> Answer<cascade_cli::tags::Settings> {
    cascade_cli::tags::settings(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn tags_set_settings(settings: cascade_cli::tags::Settings) -> Answer<cascade_cli::tags::Settings> {
    cascade_cli::tags::set_settings(&ws()?, settings).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn tags_poll(app: AppHandle) -> Answer<Vec<cascade_cli::tags::Answer>> {
    cascade_cli::tags::poll(&ws()?, Some(&notice_sender(&app))).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn se_search(query: se::Query) -> Answer<se::Results> {
    se::search(&ws()?, &query).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn se_overview(results: se::Results, model: Option<String>) -> Answer<String> {
    se::overview(&ws()?, &results, model.as_deref()).await.map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn se_settings() -> Answer<se::Settings> {
    Ok(se::settings(&ws()?))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn se_save_settings(settings: se::Settings) -> Answer<se::Settings> {
    se::save_settings(&ws()?, &settings).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn se_block_site(site: String) -> Answer<se::Settings> {
    se::block_site(&ws()?, &site).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn se_lists() -> Answer<Vec<se::lists::ListStatus>> {
    Ok(se::lists::status(&ws()?))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn se_list_enabled(id: String, on: bool) -> Answer<Vec<se::lists::ListStatus>> {
    let workspace = ws()?;
    se::lists::set_enabled(&workspace, &id, on).map_err(fail)?;
    Ok(se::lists::status(&workspace))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn shield_settings() -> Answer<se::lists::Shield> {
    Ok(se::lists::shield(&ws()?))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn shield_save(shield: se::lists::Shield) -> Answer<se::lists::Shield> {
    let workspace = ws()?;
    se::lists::set_shield(&workspace, shield).map_err(fail)?;
    Ok(se::lists::shield(&workspace))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn se_custom_rules(rules: String) -> Answer<()> {
    se::lists::set_custom_rules(&ws()?, &rules).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn se_update_lists() -> Answer<Vec<se::lists::Update>> {
    Ok(se::lists::update(&ws()?).await)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn se_history(limit: usize) -> Answer<Vec<se::history::Entry>> {
    se::history::list(&ws()?, limit.clamp(1, 500)).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn se_forget(query: Option<String>) -> Answer<usize> {
    se::history::forget(&ws()?, query.as_deref()).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn maps_places(query: String, language: Option<String>) -> Answer<Vec<se::Item>> {
    let workspace = ws()?;
    features::require(&workspace, "search.maps").map_err(fail)?;
    let policy = cascade_cli::network::load(&workspace).map_err(fail)?;
    se::engines::places(&policy, &query, language.as_deref().unwrap_or("en")).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn maps_route(
    points: Vec<se::maps::Point>,
    profile: se::maps::Profile,
    how: String,
) -> Answer<se::maps::Route> {
    let workspace = ws()?;
    features::require(&workspace, "search.maps").map_err(fail)?;
    match how.as_str() {
        "drawn" => se::maps::drawn(&points, profile).map_err(fail),
        "offline" => se::maps::route_offline(&cascade_cli::network::load(&workspace).map_err(fail)?, &points, profile)
            .await
            .map_err(fail),
        _ => se::maps::route_online(&cascade_cli::network::load(&workspace).map_err(fail)?, &points, profile)
            .await
            .map_err(fail),
    }
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn explore_access(vertical: cascade_cli::explore::Vertical) -> Answer<cascade_cli::explore::Access> {
    cascade_cli::explore::access(&ws()?, vertical).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn explore_allow(vertical: cascade_cli::explore::Vertical) -> Answer<cascade_cli::explore::Access> {
    cascade_cli::explore::allow(&ws()?, vertical).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn finance_markets(base: Option<String>) -> Answer<cascade_cli::explore::Markets> {
    cascade_cli::explore::markets(&ws()?, base.as_deref().unwrap_or("USD")).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn finance_quote(symbol: String, range: String) -> Answer<cascade_cli::explore::Quote> {
    cascade_cli::explore::quote(&ws()?, &symbol, &range).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn finance_search(query: String) -> Answer<Vec<cascade_cli::explore::Ticker>> {
    cascade_cli::explore::tickers(&ws()?, &query).await.map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn finance_book() -> Answer<cascade_cli::portfolio::Book> {
    cascade_cli::portfolio::book(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn finance_holding_save(holding: cascade_cli::portfolio::Holding) -> Answer<cascade_cli::portfolio::Book> {
    cascade_cli::portfolio::save_holding(&ws()?, holding).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn finance_holding_remove(id: String) -> Answer<cascade_cli::portfolio::Book> {
    cascade_cli::portfolio::remove_holding(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn finance_alert_save(alert: cascade_cli::portfolio::Alert) -> Answer<cascade_cli::portfolio::Book> {
    cascade_cli::portfolio::save_alert(&ws()?, alert).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn finance_alert_remove(id: String) -> Answer<cascade_cli::portfolio::Book> {
    cascade_cli::portfolio::remove_alert(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn finance_alert_fired(id: String) -> Answer<cascade_cli::portfolio::Book> {
    cascade_cli::portfolio::fire(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn finance_watchlist(list: Option<Vec<String>>) -> Answer<Vec<String>> {
    cascade_cli::explore::watchlist(&ws()?, list).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn health_search(query: String) -> Answer<cascade_cli::explore::Health> {
    cascade_cli::explore::health(&ws()?, &query).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn academic_search(
    query: String,
    source: String,
    sort: cascade_cli::explore::Sort,
) -> Answer<Vec<cascade_cli::explore::Paper>> {
    cascade_cli::explore::papers(&ws()?, &query, &source, sort).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn patent_search(
    query: String,
    sort: cascade_cli::explore::Sort,
) -> Answer<(usize, Vec<cascade_cli::explore::Patent>)> {
    cascade_cli::explore::patents(&ws()?, &query, sort).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn explore_overview(
    question: String,
    sources: Vec<cascade_cli::explore::Source>,
    model: Option<String>,
    space: Option<String>,
) -> Answer<String> {
    cascade_cli::explore::overview(&ws()?, &question, sources, model.as_deref(), space.as_deref()).await.map_err(fail)
}

#[derive(serde::Serialize)]
pub struct SpaceView {
    id: &'static str,
    name: &'static str,
    default: &'static str,
    instructions: String,
    in_chats: bool,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn spaces_get() -> Answer<Vec<SpaceView>> {
    let config = cascade_cli::config::load(&ws()?).map_err(fail)?;
    Ok(cascade_cli::spaces::SPACES
        .iter()
        .map(|s| {
            let setting = config.spaces.get(s.id).cloned().unwrap_or_default();
            SpaceView {
                id: s.id,
                name: s.name,
                default: s.default,
                instructions: setting.instructions,
                in_chats: setting.in_chats,
            }
        })
        .collect())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn spaces_set(id: String, instructions: String, in_chats: bool) -> Answer<Vec<SpaceView>> {
    let workspace = ws()?;
    cascade_cli::spaces::find(&id).ok_or_else(|| format!("{id} is not a space"))?;
    let mut config = cascade_cli::config::load(&workspace).map_err(fail)?;
    config.spaces.insert(id, cascade_cli::spaces::Setting { instructions, in_chats });
    cascade_cli::config::apply_update(&workspace, config, false).map_err(fail)?;
    spaces_get()
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn maps_local_regions() -> Answer<Vec<cascade_cli::osm::Region>> {
    Ok(cascade_cli::osm::regions(&ws()?))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn maps_local_remove(id: String) -> Answer<()> {
    cascade_cli::osm::remove(&ws()?, &id).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn maps_local_view(
    south: f64,
    west: f64,
    north: f64,
    east: f64,
    zoom: u32,
) -> Answer<cascade_cli::osm::View> {
    blocking(move |w| cascade_cli::osm::view(&w, south, west, north, east, zoom)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn maps_local_places(query: String) -> Answer<Vec<serde_json::Value>> {
    blocking(move |w| cascade_cli::osm::places(&w, &query)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn maps_local_route(points: Vec<se::maps::Point>, profile: se::maps::Profile) -> Answer<se::maps::Route> {
    blocking(move |w| cascade_cli::osm::route(&w, &points, profile)).await
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn maps_gpx(points: Vec<se::maps::Point>, profile: se::maps::Profile, name: String) -> Answer<String> {
    let route = se::maps::drawn(&points, profile).map_err(fail)?;
    Ok(se::maps::gpx(&route, &name))
}

#[derive(Serialize)]
pub struct LensView {
    clean: se::lens::Stripped,
    preview: String,
    found: Vec<String>,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn lens_strip(image: String) -> Answer<LensView> {
    features::require(&ws()?, "search.lens").map_err(fail)?;
    let bytes = api::base64_decode(&image).map_err(fail)?;
    let found = se::lens::detect_metadata(&bytes);
    let clean = se::lens::strip(&bytes).map_err(fail)?;
    let preview = api::base64(&clean.bytes);
    Ok(LensView { clean, preview, found })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn lens_reverse(image: String, engines: Vec<String>, confirmed: bool) -> Answer<Vec<se::lens::Reverse>> {
    let workspace = ws()?;
    features::require(&workspace, "search.lens").map_err(fail)?;
    let clean = se::lens::strip(&api::base64_decode(&image).map_err(fail)?).map_err(fail)?;
    let policy = cascade_cli::network::load(&workspace).map_err(fail)?;
    se::lens::reverse_search(&policy, &clean, &engines, confirmed).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn lens_hash(path: String) -> Answer<se::lens::Known> {
    let workspace = ws()?;
    let file = inside(&workspace, &path).or_else(|_| std::fs::canonicalize(&path).map_err(|e| e.to_string()))?;
    let (sha256, bytes) = se::lens::hash_file(&file).map_err(fail)?;
    let policy = cascade_cli::network::load(&workspace).map_err(fail)?;
    se::lens::lookup(&policy, &sha256, bytes).await.map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn document_read(path: String) -> Answer<documents::Document> {
    let workspace = ws()?;
    features::require(&workspace, "tool.documents").map_err(fail)?;
    documents::read(&inside(&workspace, &path)?).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_status() -> Answer<git::Status> {
    git::status(&repo()?).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_diff(staged: bool, path: Option<String>) -> Answer<git::Diff> {
    git::diff(&repo()?, staged, path.as_deref()).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_log(limit: usize, path: Option<String>) -> Answer<Vec<git::Commit>> {
    git::log(&repo()?, limit, path.as_deref()).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn minis_overview() -> Answer<serde_json::Value> {
    Ok(cascade_cli::containers::overview().await)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn minis_pull(reference: String) -> Answer<cascade_cli::containers::Pulled> {
    cascade_cli::containers::pull(&ws()?, &reference).await.map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn minis_convert(manifest: String) -> Answer<serde_json::Value> {
    cascade_cli::containers::convert(&manifest).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn minis_apply(manifest: String) -> Answer<String> {
    cascade_cli::containers::apply(&ws()?, &manifest).await.map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn minis_stop(id: String) -> Answer<()> {
    cascade_cli::containers::stop(&id).map_err(fail)
}

/// The helpers with their latest report, and which helper agents are installed.
#[tauri::command(async, rename_all = "snake_case")]
pub fn herd_list() -> Answer<serde_json::Value> {
    use cascade_cli::herd;
    let workspace = ws()?;
    let helpers: Vec<serde_json::Value> = herd::list(&workspace)
        .into_iter()
        .map(|h| {
            let last = herd::reports(&workspace, &h.id).ok().and_then(|r| r.last().cloned());
            serde_json::json!({ "helper": h, "last": last })
        })
        .collect();
    let agents: Vec<serde_json::Value> = herd::AGENTS
        .iter()
        .map(|a| {
            let installed = *a == "cascade"
                || cascade_cli::agents::find(a).is_ok_and(|f| cascade_cli::agents::locate(f.program).is_some());
            serde_json::json!({ "id": a, "installed": installed })
        })
        .collect();
    Ok(serde_json::json!({ "helpers": helpers, "agents": agents }))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn herd_detail(id: String) -> Answer<serde_json::Value> {
    use cascade_cli::herd;
    let workspace = ws()?;
    Ok(
        serde_json::json!({ "helper": herd::load(&workspace, &id).map_err(fail)?, "reports": herd::reports(&workspace, &id).map_err(fail)?, "log": herd::log(&workspace, &id, 60_000).map_err(fail)? }),
    )
}

#[tauri::command(rename_all = "snake_case")]
pub async fn herd_start(agent: String, task: String) -> Answer<cascade_cli::herd::Helper> {
    cascade_cli::herd::start(&ws()?, &agent, &task, None).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn herd_send(id: String, message: String) -> Answer<cascade_cli::herd::Helper> {
    cascade_cli::herd::send(&ws()?, &id, &message).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn herd_stop(id: String) -> Answer<()> {
    cascade_cli::herd::stop(&ws()?, &id).map(|_| ()).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn herd_remove(id: String) -> Answer<()> {
    cascade_cli::herd::remove(&ws()?, &id).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_graph(limit: Option<usize>) -> Answer<git::Graph> {
    git::graph(&repo()?, limit.unwrap_or(400)).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_show(id: String) -> Answer<git::Diff> {
    git::show(&repo()?, &id).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_branches() -> Answer<Vec<(String, bool)>> {
    git::branches(&repo()?).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_switch(branch: String, create: bool) -> Answer<()> {
    git::switch(&repo()?, &branch, create).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_stage(paths: Vec<String>) -> Answer<()> {
    git::stage(&repo()?, &paths).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_unstage(paths: Vec<String>) -> Answer<()> {
    git::unstage(&repo()?, &paths).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_commit(message: String, allow_secrets: bool) -> Answer<String> {
    git::commit(&repo()?, &message, allow_secrets).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_message(model: Option<String>) -> Answer<String> {
    let workspace = ws()?;
    let reference = match model {
        Some(m) => m,
        None => cascade_cli::model::adapter::default_reference(&workspace).map_err(fail)?,
    };
    git::draft_message(&workspace, &reference).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn git_remote(action: String, remote: String, branch: Option<String>) -> Answer<String> {
    let workspace = ws()?;
    match action.as_str() {
        "fetch" => git::fetch(&workspace, &remote).await,
        "pull" => git::pull(&workspace, &remote).await,
        "push" => git::push(&workspace, &remote, branch.as_deref().unwrap_or("main")).await,
        other => Err(anyhow::anyhow!("unknown git action {other}")),
    }
    .map_err(fail)
}

#[derive(Serialize)]
pub struct Sound {
    media_type: String,
    data: String,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn voice_settings() -> Answer<voice::Settings> {
    Ok(voice::settings(&ws()?))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn voice_save(settings: voice::Settings) -> Answer<voice::Settings> {
    let workspace = ws()?;
    voice::save(&workspace, &settings).map_err(fail)?;
    Ok(voice::settings(&workspace))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn voice_speak(text: String) -> Answer<Vec<Sound>> {
    let audio = voice::speak(&ws()?, &text).await.map_err(fail)?;
    Ok(audio.into_iter().map(|a| Sound { media_type: a.media_type.into(), data: api::base64(&a.data) }).collect())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn voice_transcribe(data: String, media_type: String) -> Answer<String> {
    voice::transcribe(&ws()?, api::base64_decode(&data).map_err(fail)?, &media_type).await.map_err(fail)
}

/// The built-in voice's state; with `start`, begins fetching it.
#[tauri::command(rename_all = "snake_case")]
pub async fn voice_builtin(start: bool) -> Answer<String> {
    let workspace = ws()?;
    if start {
        voice::fetch_builtin(&workspace);
    }
    Ok(voice::builtin_state(&workspace))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn voice_voices() -> Answer<Vec<String>> {
    voice::system_voices().await.map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn voice_chime(kind: voice::Chime) -> Answer<Sound> {
    let settings = voice::settings(&ws()?);
    Ok(Sound { media_type: "audio/wav".into(), data: api::base64(&voice::chime(kind, settings.sounds.volume)) })
}

#[derive(Serialize)]
pub struct NewKey {
    key: gateway::Key,
    secret: String,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_keys() -> Answer<Vec<gateway::Key>> {
    gateway::keys(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_create_key(label: String, scopes: gateway::Scopes, limits: gateway::Limits) -> Answer<NewKey> {
    let (key, secret) = gateway::create_key(&ws()?, &label, scopes, limits).map_err(fail)?;
    Ok(NewKey { key, secret })
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_update_key(
    id: String,
    label: Option<String>,
    scopes: gateway::Scopes,
    limits: gateway::Limits,
) -> Answer<gateway::Key> {
    gateway::update_key(&ws()?, &id, label.as_deref(), scopes, limits).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_revoke(id: String) -> Answer<gateway::Key> {
    gateway::revoke(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_delete(id: String) -> Answer<()> {
    gateway::delete_key(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_forget_client(key: String, client: String) -> Answer<gateway::Key> {
    gateway::forget_client(&ws()?, &key, &client).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_routers() -> Answer<Vec<gateway::Router>> {
    Ok(gateway::routers(&ws()?))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_set_routers(routers: Vec<gateway::Router>) -> Answer<Vec<gateway::Router>> {
    let workspace = ws()?;
    gateway::set_routers(&workspace, &routers).map_err(fail)?;
    Ok(gateway::routers(&workspace))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_billing() -> Answer<gateway::Billing> {
    Ok(gateway::billing(&ws()?))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_set_billing(billing: gateway::Billing) -> Answer<gateway::Billing> {
    let workspace = ws()?;
    gateway::set_billing(&workspace, &billing).map_err(fail)?;
    Ok(gateway::billing(&workspace))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_totals(key: Option<String>, days: i64) -> Answer<gateway::Totals> {
    gateway::totals(&ws()?, key.as_deref(), chrono_days(days)).map_err(fail)
}

fn chrono_days(days: i64) -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now() - chrono::Duration::days(days.clamp(1, 3650))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_start(app: AppHandle, state: State<'_, Toolkit>, port: Option<u16>, lan: Option<bool>) -> Answer<u16> {
    let workspace = ws()?;
    features::require(&workspace, "gateway").map_err(fail)?;
    let port = port.unwrap_or(gateway::DEFAULT_PORT);
    gateway::check_port(port).map_err(fail)?;
    let mut slot = state.gateway.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_some() {
        return Err("the gateway is already running".into());
    }
    let emitter = app.clone();
    let server = gateway::Gateway::new(
        &workspace,
        port,
        Some(Arc::new(move |pending| {
            let _ = emitter.emit("toolkit://gateway-approval", pending);
        })),
    );
    server.set_lan(lan.unwrap_or(false));
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let running = server.clone();
    let errors = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = gateway::serve(running, async move {
            let _ = stopped.await;
        })
        .await
        {
            let _ = errors.emit("toolkit://gateway-stopped", format!("{error:#}"));
        }
    });
    *slot = Some((server, stop));
    Ok(port)
}

/// The port the gateway listens on, or `None` when it is stopped.
#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_status(state: State<'_, Toolkit>) -> Answer<Option<u16>> {
    Ok(state.gateway.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(g, _)| g.port()))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_traffic(state: State<'_, Toolkit>, clear: Option<bool>) -> Answer<Vec<gateway::Traffic>> {
    let slot = state.gateway.lock().unwrap_or_else(|e| e.into_inner());
    let Some((server, _)) = slot.as_ref() else { return Ok(Vec::new()) };
    if clear == Some(true) {
        server.clear_traffic();
    }
    Ok(server.traffic())
}

/// The model the local engine keeps in memory.
#[tauri::command(async, rename_all = "snake_case")]
pub fn loaded_models() -> Answer<Vec<cascade_cli::engine::service::Resident>> {
    Ok(cascade_cli::engine::service::resident().into_iter().collect())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn unload_model() -> Answer<()> {
    cascade_cli::engine::service::unload().map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn gateway_stop(state: State<'_, Toolkit>) -> Answer<()> {
    if let Some(tunnel) = TUNNEL.lock().await.take() {
        tunnel.close().await;
    }
    if let Some((_, stop)) = state.gateway.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = stop.send(());
    }
    Ok(())
}

static TUNNEL: tokio::sync::Mutex<Option<cascade_cli::tunnel::Tunnel>> = tokio::sync::Mutex::const_new(None);

#[derive(Serialize)]
pub struct Exposure {
    lan: bool,
    lan_url: Option<String>,
    /// The SHA-256 fingerprint of the certificate devices on the local network see, to pin it.
    lan_fingerprint: Option<String>,
    tunnel: Option<String>,
    relay: Option<String>,
    relays: &'static [cascade_cli::tunnel::Relay],
}

/// Who besides this computer can reach the API: devices on the local network, the internet through a tunnel.
#[tauri::command(rename_all = "snake_case")]
pub async fn gateway_exposure(state: State<'_, Toolkit>) -> Answer<Exposure> {
    let (lan, port) = state
        .gateway
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|(g, _)| (g.lan(), g.port()))
        .unwrap_or((false, 0));
    let mut slot = TUNNEL.lock().await;
    if slot.as_ref().is_some_and(|t| !t.is_open()) {
        *slot = None;
    }
    Ok(Exposure {
        lan,
        lan_url: lan.then(gateway::lan_address).flatten().map(|ip| format!("https://{ip}:{port}/v1")),
        lan_fingerprint: if lan {
            ws().ok().and_then(|w| gateway::lan_tls(&w).ok()).map(|(_, fingerprint)| fingerprint)
        } else {
            None
        },
        tunnel: slot.as_ref().map(|t| format!("{}/v1", t.url)),
        relay: slot.as_ref().map(|t| t.relay.name.to_string()),
        relays: cascade_cli::tunnel::RELAYS,
    })
}

/// Opens a public HTTPS address for the running API through `relay`.
#[tauri::command(rename_all = "snake_case")]
pub async fn tunnel_open(state: State<'_, Toolkit>, relay: String) -> Answer<String> {
    let workspace = ws()?;
    let server = state
        .gateway
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|(g, _)| g.clone())
        .ok_or("start the API server first")?;
    let relay = cascade_cli::tunnel::relay(&relay).map_err(fail)?;
    let mut slot = TUNNEL.lock().await;
    if let Some(old) = slot.take() {
        old.close().await;
    }
    let tunnel = cascade_cli::tunnel::open(&workspace, relay, server.port()).await.map_err(fail)?;
    server.allow_host(Some(&tunnel.url));
    let url = tunnel.url.clone();
    *slot = Some(tunnel);
    Ok(url)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn tunnel_close(state: State<'_, Toolkit>) -> Answer<()> {
    if let Some(tunnel) = TUNNEL.lock().await.take() {
        tunnel.close().await;
    }
    if let Some((server, _)) = state.gateway.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        server.allow_host(None);
    }
    Ok(())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_pending(state: State<'_, Toolkit>) -> Answer<Vec<gateway::Pending>> {
    Ok(state.gateway.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(g, _)| g.pending()).unwrap_or_default())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn gateway_answer(state: State<'_, Toolkit>, id: String, allow: bool) -> Answer<()> {
    let slot = state.gateway.lock().unwrap_or_else(|e| e.into_inner());
    slot.as_ref().ok_or_else(|| "the gateway is not running".to_string())?.0.answer(&id, allow).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn notebooks_list() -> Answer<Vec<notebooks::Notebook>> {
    Ok(notebooks::list(&ws()?))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn notebook_create(title: String) -> Answer<notebooks::Notebook> {
    notebooks::create(&ws()?, &title).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn notebook_get(id: String) -> Answer<notebooks::Notebook> {
    notebooks::get(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn notebook_rename(id: String, title: String) -> Answer<notebooks::Notebook> {
    notebooks::rename(&ws()?, &id, &title).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn notebook_delete(id: String) -> Answer<()> {
    notebooks::delete(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn notebook_add_document(id: String, path: String) -> Answer<notebooks::Source> {
    let workspace = ws()?;
    notebooks::add_document(&workspace, &id, &inside(&workspace, &path)?).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn notebook_add_web(id: String, url: String) -> Answer<notebooks::Source> {
    notebooks::add_web(&ws()?, &id, &url).await.map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn notebook_add_text(id: String, title: String, text: String) -> Answer<notebooks::Source> {
    notebooks::add_text(&ws()?, &id, &title, notebooks::SourceKind::Text, "typed", &text, Vec::new()).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn notebook_add_chat(id: String, session: String) -> Answer<notebooks::Source> {
    let workspace = ws()?;
    let chat = session::load(&workspace, &session).map_err(fail)?;
    let text = session::transcript(&chat.messages);
    notebooks::add_text(&workspace, &id, &chat.title, notebooks::SourceKind::Chat, &session, &text, Vec::new())
        .map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn notebook_source(
    id: String,
    source: String,
    enabled: Option<bool>,
    remove: Option<bool>,
) -> Answer<notebooks::Notebook> {
    let workspace = ws()?;
    if remove.unwrap_or(false) {
        return notebooks::remove_source(&workspace, &id, &source).map_err(fail);
    }
    notebooks::set_source(&workspace, &id, &source, enabled.unwrap_or(true)).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn notebook_source_text(id: String, source: String) -> Answer<String> {
    notebooks::source_text(&ws()?, &id, &source).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn notebook_ask(id: String, question: String, model: Option<String>) -> Answer<notebooks::Answer> {
    notebooks::ask(&ws()?, &id, &question, model.as_deref()).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn notebook_generate(
    id: String,
    output: notebooks::Output,
    model: Option<String>,
) -> Answer<notebooks::Note> {
    notebooks::generate(&ws()?, &id, output, model.as_deref()).await.map_err(fail)
}

#[derive(Serialize)]
pub struct Overview {
    note: notebooks::Note,
    audio: Vec<Sound>,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn notebook_audio(id: String, model: Option<String>) -> Answer<Overview> {
    let (note, audio) = notebooks::audio_overview(&ws()?, &id, model.as_deref()).await.map_err(fail)?;
    Ok(Overview {
        note,
        audio: audio
            .into_iter()
            .map(|a| Sound { media_type: a.media_type.into(), data: api::base64(&a.data) })
            .collect(),
    })
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn notebook_note(
    id: String,
    title: Option<String>,
    text: Option<String>,
    remove: Option<String>,
) -> Answer<notebooks::Notebook> {
    let workspace = ws()?;
    if let Some(note) = remove {
        return notebooks::remove_note(&workspace, &id, &note).map_err(fail);
    }
    notebooks::add_note(&workspace, &id, title.as_deref().unwrap_or("Note"), text.as_deref().unwrap_or(""), None)
        .map_err(fail)?;
    notebooks::get(&workspace, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn scrapbox_list() -> Answer<Vec<scrapbox::Summary>> {
    scrapbox::list(&ws()?).map_err(fail)
}

/// Ideas kept from deleted chats and projects, newest first (the Ideas page).
#[tauri::command(async)]
pub fn ideas_list() -> Answer<Vec<scrapbox::Page>> {
    scrapbox::ideas(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn scrapbox_page(title: String) -> Answer<scrapbox::Graph> {
    scrapbox::graph(&ws()?, &title).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn scrapbox_put(title: String, text: String) -> Answer<scrapbox::Graph> {
    let workspace = ws()?;
    let page = scrapbox::put(&workspace, &title, &text).map_err(fail)?;
    scrapbox::graph(&workspace, &page.title).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn scrapbox_rename(from: String, to: String, update_links: bool) -> Answer<usize> {
    scrapbox::rename(&ws()?, &from, &to, update_links).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn scrapbox_delete(title: String) -> Answer<()> {
    scrapbox::delete(&ws()?, &title).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn scrapbox_pin(title: String, pinned: bool) -> Answer<scrapbox::Page> {
    scrapbox::pin(&ws()?, &title, pinned).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn scrapbox_search(query: String, limit: usize) -> Answer<Vec<scrapbox::Summary>> {
    scrapbox::search(&ws()?, &query, limit).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn media_chart(chart: media::Chart) -> Answer<String> {
    features::require(&ws()?, "media.generation").map_err(fail)?;
    media::chart_svg(&chart).map_err(fail)
}

#[derive(Serialize)]
pub struct EditedImage {
    data: String,
    width: u32,
    height: u32,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn media_image(data: String, ops: Vec<media::ImageOp>, out: media::ImageOut) -> Answer<EditedImage> {
    let (bytes, width, height) =
        media::edit_image(&api::base64_decode(&data).map_err(fail)?, &ops, out).map_err(fail)?;
    Ok(EditedImage { data: api::base64(&bytes), width, height })
}

#[derive(Serialize)]
pub struct EditedAudio {
    data: String,
    seconds: f64,
    peaks: Vec<f32>,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn media_audio(data: String, ops: Vec<media::AudioOp>, buckets: Option<usize>) -> Answer<EditedAudio> {
    let audio = media::read_wav(&api::base64_decode(&data).map_err(fail)?).map_err(fail)?;
    let edited = media::edit_audio(audio, &ops).map_err(fail)?;
    Ok(EditedAudio {
        peaks: media::peaks(&edited, buckets.unwrap_or(200)),
        seconds: edited.seconds(),
        data: api::base64(&media::write_wav(&edited)),
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn media_video(folder: String, input: String, output: String, op: media::VideoOp) -> Answer<()> {
    let workspace = ws()?;
    media::edit_video(&inside(&workspace, &folder)?, &input, &output, &op).await.map_err(fail)
}

#[derive(Deserialize)]
pub struct BrowserRequest {
    url: String,
    source: Option<String>,
    kind: Option<se::filters::Resource>,
    local_pages: Option<bool>,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn browser_check(request: BrowserRequest) -> Answer<cascade_cli::browser::Decision> {
    let workspace = ws()?;
    let mut options = cascade_cli::browser::Options::for_workspace(&workspace);
    options.local_pages = request.local_pages.unwrap_or(false);
    Ok(cascade_cli::browser::decide(
        &workspace,
        &request.url,
        request.source.as_deref(),
        request.kind.unwrap_or(se::filters::Resource::Document),
        cascade_cli::browser::Initiator::User,
        options,
    ))
}

async fn blocking<T: Send + 'static>(work: impl FnOnce(PathBuf) -> anyhow::Result<T> + Send + 'static) -> Answer<T> {
    let workspace = ws()?;
    tauri::async_runtime::spawn_blocking(move || work(workspace)).await.map_err(|e| e.to_string())?.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn graph_status() -> Answer<codegraph::Fresh> {
    blocking(|w| codegraph::status(&w)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn graph_find(question: String, limit: Option<usize>) -> Answer<Vec<codegraph::Hit>> {
    blocking(move |w| codegraph::find(&w, &question, limit.unwrap_or(20))).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn graph_api(path: String) -> Answer<codegraph::FileApi> {
    blocking(move |w| codegraph::file_api(&w, &path)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn graph_trace(
    symbol: String,
    direction: codegraph::Direction,
    depth: Option<usize>,
) -> Answer<codegraph::Trace> {
    blocking(move |w| codegraph::trace(&w, &symbol, direction, depth.unwrap_or(2))).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn graph_grep(pattern: String, limit: Option<usize>) -> Answer<codegraph::Grep> {
    blocking(move |w| codegraph::grep(&w, &pattern, limit.unwrap_or(200))).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn graph_map(tokens: Option<usize>) -> Answer<String> {
    blocking(move |w| codegraph::map(&w, tokens.unwrap_or(2000))).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn graph_impact(paths: Option<Vec<String>>) -> Answer<codegraph::Impact> {
    let paths = match paths {
        Some(paths) => paths,
        None => git::status(&ws()?).await.map_err(fail)?.files.into_iter().map(|f| f.path).collect(),
    };
    blocking(move |w| codegraph::impact(&w, &paths)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn graph_view(limit: Option<usize>) -> Answer<codegraph::View> {
    blocking(move |w| codegraph::view(&w, limit.unwrap_or(1500))).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn graph_summarize(
    model: Option<String>,
    allow_cloud: bool,
    limit: Option<usize>,
) -> Answer<codegraph::Summarized> {
    codegraph::summarize(&ws()?, model.as_deref(), allow_cloud, limit.unwrap_or(20)).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub fn graph_clear() -> Answer<()> {
    codegraph::clear(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mods_list() -> Answer<mods::Catalog> {
    Ok(mods::catalog(&ws()?))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mods_install(path: String) -> Answer<mods::Manifest> {
    mods::install(&ws()?, Path::new(&path)).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mods_remove(id: String) -> Answer<()> {
    mods::remove(&ws()?, &id).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mods_set(id: String, on: bool) -> Answer<mods::Catalog> {
    let workspace = ws()?;
    mods::set_enabled(&workspace, &id, on).map_err(fail)?;
    Ok(mods::catalog(&workspace))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mods_theme(name: String) -> Answer<Option<mods::Theme>> {
    Ok(mods::theme(&ws()?, &name))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mods_template() -> Answer<String> {
    Ok(mods::TEMPLATE.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mcp_set_limits(id: String, limits: cascade_cli::security::job::Limits) -> Answer<connectors::mcp::Server> {
    connectors::mcp::set_limits(&ws()?, &id, limits).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn firewall_set(
    rules: Vec<cascade_cli::network::firewall::Rule>,
    block_trackers: bool,
) -> Answer<cascade_cli::network::Policy> {
    cascade_cli::network::set_firewall(&ws()?, rules, block_trackers).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn firewall_get() -> Answer<cascade_cli::network::Policy> {
    cascade_cli::network::load(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn firewall_log() -> Vec<cascade_cli::network::firewall::Entry> {
    cascade_cli::network::firewall::log()
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn firewall_clear_log() {
    cascade_cli::network::firewall::clear_log()
}

/// --- personal data: health exports, practice portfolios, Binance -----------------------------
#[derive(Serialize)]
pub struct HealthView {
    pub sources: Vec<String>,
    pub first: Option<String>,
    pub last: Option<String>,
    pub trends: Vec<cascade_cli::wellness::Trend>,
    pub days: Vec<(String, cascade_cli::wellness::Day)>,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn health_data(days: usize) -> Answer<HealthView> {
    let store = cascade_cli::wellness::load(&ws()?).map_err(fail)?;
    let trends = cascade_cli::wellness::trends(&store, 7);
    let rows: Vec<(String, cascade_cli::wellness::Day)> =
        store.days.iter().rev().take(days.clamp(1, 366)).map(|(k, v)| (k.clone(), v.clone())).collect();
    Ok(HealthView {
        first: store.days.keys().next().cloned(),
        last: store.days.keys().last().cloned(),
        sources: store.sources,
        trends,
        days: rows,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn health_import(app: AppHandle, folder: bool) -> Answer<Option<cascade_cli::wellness::Imported>> {
    use tauri_plugin_dialog::DialogExt;
    let picker = app.dialog().file().set_title(if folder {
        "Samsung Health export folder"
    } else {
        "Apple Health or Samsung Health export"
    });
    let chosen = if folder {
        tauri::async_runtime::spawn_blocking(move || crate::pick_folder(picker)).await.map_err(|e| e.to_string())?
    } else {
        let picker = picker.add_filter("Health export", &["zip", "xml", "csv"]);
        tauri::async_runtime::spawn_blocking(move || picker.blocking_pick_file()).await.map_err(|e| e.to_string())?
    };
    let Some(chosen) = chosen else { return Ok(None) };
    let path = chosen.into_path().map_err(|e| e.to_string())?;
    let workspace = ws()?;
    tauri::async_runtime::spawn_blocking(move || cascade_cli::wellness::import(&workspace, &path))
        .await
        .map_err(|e| e.to_string())?
        .map(Some)
        .map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn health_forget() -> Answer<()> {
    cascade_cli::wellness::forget(&ws()?).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn finance_paper_create(name: String, cash: f64) -> Answer<cascade_cli::portfolio::Book> {
    cascade_cli::portfolio::paper_create(&ws()?, &name, cash).map_err(fail)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn finance_paper_remove(id: String) -> Answer<cascade_cli::portfolio::Book> {
    cascade_cli::portfolio::paper_remove(&ws()?, &id).map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn finance_paper_order(
    account: String,
    symbol: String,
    side: String,
    quantity: f64,
) -> Answer<cascade_cli::portfolio::Valuation> {
    let workspace = ws()?;
    cascade_cli::portfolio::paper_order(&workspace, &account, &symbol, &side, quantity).await.map_err(fail)?;
    cascade_cli::portfolio::paper_value(&workspace, &account).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn finance_paper_value(account: String) -> Answer<cascade_cli::portfolio::Valuation> {
    cascade_cli::portfolio::paper_value(&ws()?, &account).await.map_err(fail)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn finance_binance(import: bool) -> Answer<Vec<cascade_cli::portfolio::ExchangeBalance>> {
    let workspace = ws()?;
    let settings = connectors::configured(&workspace, "binance").map_err(fail)?;
    let key = settings
        .get("api_key")
        .filter(|k| !k.is_empty())
        .ok_or("add a read-only Binance API key under Connectors first")?;
    let secret = settings
        .get("api_secret")
        .filter(|k| !k.is_empty())
        .ok_or("add the Binance API secret under Connectors first")?;
    let policy = cascade_cli::network::load(&workspace).map_err(fail)?;
    let balances = cascade_cli::portfolio::binance_balances(
        &policy,
        settings.get("base_url").map(String::as_str).unwrap_or(""),
        key,
        secret,
    )
    .await
    .map_err(fail)?;
    if import {
        cascade_cli::portfolio::import_balances(&workspace, "Binance", &balances).map_err(fail)?;
    }
    Ok(balances)
}

#[derive(serde::Serialize)]
pub struct CodingAgent {
    #[serde(flatten)]
    agent: cascade_cli::agents::Agent,
    installed: bool,
}

#[derive(serde::Serialize)]
pub struct CodingAgents {
    agents: Vec<CodingAgent>,
    /// (reference, label, local) for every model the agents may use.
    models: Vec<(String, String, bool)>,
    default: Option<String>,
}

/// The coding agents Cascade can start, which of them are installed, and the models they can run on.
#[tauri::command(async, rename_all = "snake_case")]
pub fn coding_agents() -> Answer<CodingAgents> {
    let workspace = ws()?;
    let agents = cascade_cli::agents::AGENTS
        .iter()
        .map(|a| CodingAgent { agent: *a, installed: cascade_cli::agents::locate(a.program).is_some() })
        .collect();
    let models =
        cascade_cli::model::adapter::catalog(&workspace).into_iter().map(|c| (c.reference, c.label, c.local)).collect();
    Ok(CodingAgents { agents, models, default: cascade_cli::model::adapter::default_reference(&workspace).ok() })
}

/// Opens a terminal in `folder` running `agent` on `model` through the gateway (started here when it is off).
#[tauri::command(async, rename_all = "snake_case")]
pub fn coding_agent_open(
    app: AppHandle,
    state: State<'_, Toolkit>,
    agent: String,
    model: Option<String>,
    folder: String,
) -> Answer<()> {
    let workspace = ws()?;
    let found = cascade_cli::agents::find(&agent).map_err(fail)?;
    if cascade_cli::agents::locate(found.program).is_none() {
        return Err(format!("{} is not installed; install it with: {}", found.name, found.install));
    }
    let port = match gateway_status(state)? {
        Some(port) => port,
        None => gateway_start(app, state, None, None)?,
    };
    let model = match model.filter(|m| !m.trim().is_empty()) {
        Some(m) => m,
        None => cascade_cli::model::adapter::default_reference(&workspace).map_err(fail)?,
    };
    let key = cascade_cli::agents::key(&workspace).map_err(fail)?;
    let launch = cascade_cli::agents::plan(found, &format!("http://127.0.0.1:{port}"), &key, &model);
    let folder = PathBuf::from(folder);
    if !folder.is_dir() {
        return Err("choose a project folder for the agent".into());
    }
    let dir = workspace.join(".cascade").join("agents");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let windows = cfg!(windows);
    let script = dir.join(format!(
        "{agent}.{}",
        if windows {
            "cmd"
        } else if cfg!(target_os = "macos") {
            "command"
        } else {
            "sh"
        }
    ));
    std::fs::write(&script, cascade_cli::agents::script(&launch, &folder, windows)).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    }
    let path = script.to_string_lossy().into_owned();
    let opened = if windows {
        std::process::Command::new("cmd").args(["/c", "start", "Cascade agent", "cmd", "/k", &path]).spawn().map(|_| ())
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").args(["-a", "Terminal", &path]).spawn().map(|_| ())
    } else {
        let terminals: [(&str, &[&str]); 5] = [
            ("x-terminal-emulator", &["-e"]),
            ("gnome-terminal", &["--"]),
            ("konsole", &["-e"]),
            ("xfce4-terminal", &["-x"]),
            ("xterm", &["-e"]),
        ];
        terminals
            .iter()
            .find(|(t, _)| cascade_cli::agents::locate(t).is_some())
            .ok_or_else(|| std::io::Error::other("no terminal emulator found"))
            .and_then(|(t, flag)| std::process::Command::new(t).args(*flag).args(["sh", &path]).spawn().map(|_| ()))
    };
    opened.map_err(|e| format!("could not open a terminal: {e}"))
}

/// Opens the system terminal in `folder` (the workspace when none is given): the title bar's terminal button.
#[tauri::command(async)]
pub fn terminal_open(folder: Option<String>) -> Answer<()> {
    let folder = match folder.filter(|f| !f.trim().is_empty()) {
        Some(f) => PathBuf::from(f),
        None => ws()?,
    };
    if !folder.is_dir() {
        return Err(format!("{} is not a folder", folder.display()));
    }
    let opened = if cfg!(windows) {
        // Windows Terminal when it is installed, else a plain console; both start in the folder.
        match cascade_cli::agents::locate("wt") {
            Some(wt) => std::process::Command::new(wt).arg("-d").arg(&folder).spawn().map(|_| ()),
            None => std::process::Command::new("cmd")
                .args(["/c", "start", "Cascade", "cmd", "/k"])
                .current_dir(&folder)
                .spawn()
                .map(|_| ()),
        }
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").args(["-a", "Terminal"]).arg(&folder).spawn().map(|_| ())
    } else {
        let terminals = [
            "x-terminal-emulator",
            "gnome-terminal",
            "konsole",
            "xfce4-terminal",
            "kitty",
            "alacritty",
            "foot",
            "xterm",
        ];
        terminals
            .iter()
            .find_map(|t| cascade_cli::agents::locate(t))
            .ok_or_else(|| std::io::Error::other("no terminal emulator found"))
            .and_then(|t| std::process::Command::new(t).current_dir(&folder).spawn().map(|_| ()))
    };
    opened.map_err(|e| format!("could not open a terminal: {e}"))
}

#[derive(serde::Serialize)]
pub struct WindowButtons {
    /// `windows`, `macos` or `linux`.
    os: &'static str,
    /// Which end of the title bar the window buttons go: `left` or `right`.
    side: &'static str,
}

/// Where the window buttons belong on this system. Windows puts them on the right and macOS on the left; on Linux the
/// desktop's own setting decides (GNOME's `button-layout`, KDE's `ButtonsOnLeft`), and the right is the fallback.
#[tauri::command(async)]
pub fn window_buttons() -> WindowButtons {
    if cfg!(windows) {
        return WindowButtons { os: "windows", side: "right" };
    }
    if cfg!(target_os = "macos") {
        return WindowButtons { os: "macos", side: "left" };
    }
    WindowButtons { os: "linux", side: if linux_buttons_on_left() { "left" } else { "right" } }
}

fn linux_buttons_on_left() -> bool {
    // GNOME and the desktops built on it: "close,minimize,maximize:appmenu" has the close button before the colon.
    let gnome = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.wm.preferences", "button-layout"])
        .output();
    if let Ok(out) = gnome
        && out.status.success()
    {
        let layout = String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_string();
        if let Some((left, _)) = layout.split_once(':') {
            return left.contains("close");
        }
    }
    // KDE: the close button is `X` in the list of buttons on the left.
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    if let Some(text) = config.and_then(|c| std::fs::read_to_string(c.join("kwinrc")).ok()) {
        let mut decoration = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                decoration = line == "[org.kde.kdecoration2]";
            } else if decoration && let Some(value) = line.strip_prefix("ButtonsOnLeft=") {
                return value.contains('X');
            }
        }
    }
    false
}

/// Where Cascade Studio is installed: beside Cascade, in its own install folder, or on PATH (`CASCADE_STUDIO` overrides).
fn editor_program() -> Option<PathBuf> {
    companion("cascade-studio", "Cascade Studio", "CASCADE_STUDIO")
}

/// A program that ships with Cascade (the installer puts it beside Cascade), in its own install folder, or on PATH.
fn companion(program: &str, folder: &str, env: &str) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(env).map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(path);
    }
    let exe = std::env::current_exe().ok()?;
    let here = exe.parent()?;
    let name = if cfg!(windows) { format!("{program}.exe") } else { program.to_string() };
    let beside =
        [here.join(&name), here.join("..").join(folder).join(&name), here.join("..").join(program).join(&name)];
    beside.into_iter().find(|p| p.is_file()).or_else(|| cascade_cli::agents::locate(program))
}

/// Opens Cascade IDE, on the workspace folder unless another folder is given.
#[tauri::command(rename_all = "snake_case")]
pub fn ide_open(folder: Option<String>) -> Answer<()> {
    let program = companion("cascade-ide", "Cascade IDE", "CASCADE_IDE")
        .ok_or("Cascade IDE is not installed; install it beside Cascade or set CASCADE_IDE to its program")?;
    let folder = match folder.filter(|f| !f.starts_with('-')) {
        Some(f) => PathBuf::from(f),
        None => ws()?,
    };
    std::process::Command::new(program)
        .arg(folder)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Cascade IDE could not start: {e}"))
}

#[derive(Serialize)]
pub struct EditorStatus {
    installed: bool,
    path: Option<String>,
}

#[tauri::command(rename_all = "snake_case")]
pub fn editor_status() -> EditorStatus {
    let path = editor_program();
    EditorStatus { installed: path.is_some(), path: path.map(|p| p.display().to_string()) }
}

/// Opens Cascade Studio on one of its apps (photo, vector, video, motion, audio, model, design, docs, sheets, slides,
/// pdf, notes, library), with files to open.
#[tauri::command(rename_all = "snake_case")]
pub fn editor_open(app: Option<String>, files: Vec<String>) -> Answer<()> {
    let program = editor_program()
        .ok_or("Cascade Studio is not installed; install it beside Cascade or set CASCADE_STUDIO to its program")?;
    let mut command = std::process::Command::new(program);
    if let Some(app) = app.filter(|a| a.chars().all(|c| c.is_ascii_alphanumeric())) {
        command.args(["--app", &app]);
    }
    command.args(files.iter().filter(|f| !f.starts_with('-')));
    command.spawn().map(|_| ()).map_err(|e| format!("Cascade Studio could not start: {e}"))
}

#[derive(Serialize)]
pub struct VideoSheet {
    data: String,
    from: f64,
    to: f64,
    tiles: Vec<f64>,
}

impl From<cascade_cli::vision::watch::Sheet> for VideoSheet {
    fn from(s: cascade_cli::vision::watch::Sheet) -> Self {
        Self { data: api::base64(&s.jpeg), from: s.from, to: s.to, tiles: s.tiles }
    }
}

#[derive(Serialize)]
pub struct VideoWatch {
    id: String,
    duration: f64,
    width: u32,
    height: u32,
    shots: usize,
    frames: usize,
    decoded: usize,
    coded: usize,
    sheets: Vec<VideoSheet>,
    transcript: Vec<cascade_cli::vision::watch::Line>,
    index: String,
}

fn video_cache(workspace: &std::path::Path) -> PathBuf {
    workspace.join(".cascade").join("cache").join("videos")
}

/// Watches a video sent as raw bytes (headers: `name`, `frames`, `per-sheet`, `transcribe`) with Cascade's own
/// watcher: keyframes first, one frame per shot, storyboard sheets and a transcript cut at pauses. The bytes are
/// kept briefly so `video_zoom` can look closer.
#[tauri::command(rename_all = "snake_case")]
pub async fn video_watch(request: tauri::ipc::Request<'_>) -> Answer<VideoWatch> {
    let workspace = ws()?;
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("expected the video's bytes".into()) };
    let bytes = bytes.clone();
    let get = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(percent_decode);
    let name = get("name").unwrap_or_else(|| "video".into());
    let extension = std::path::Path::new(&name).extension().and_then(|e| e.to_str()).map(str::to_string);
    let options = cascade_cli::vision::watch::Options {
        frames: get("frames").and_then(|v| v.parse().ok()).unwrap_or(32).clamp(1, 96),
        per_sheet: get("per-sheet").and_then(|v| v.parse().ok()).unwrap_or(16).clamp(1, 32),
    };
    let transcribe = get("transcribe").as_deref() != Some("0");
    let id = format!("{:016x}", {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        bytes.len().hash(&mut h);
        bytes[..bytes.len().min(1 << 20)].hash(&mut h);
        h.finish()
    });
    let dir = video_cache(&workspace);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Keep the four most recent clips for zooming.
    if let Ok(entries) = std::fs::read_dir(&dir) {
        let mut files: Vec<_> =
            entries.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
        files.sort();
        for (_, path) in files.iter().rev().skip(3) {
            let _ = std::fs::remove_file(path);
        }
    }
    let file = dir.join(format!("{id}.{}", extension.clone().unwrap_or_else(|| "bin".into())));
    std::fs::write(&file, &bytes).map_err(|e| e.to_string())?;
    let (data, ext) = (bytes.clone(), extension.clone());
    let watched =
        tauri::async_runtime::spawn_blocking(move || cascade_cli::vision::watch::watch(&data, ext.as_deref(), options))
            .await
            .map_err(|e| e.to_string())?
            .map_err(fail)?;
    let transcript = if transcribe {
        cascade_cli::vision::watch::transcript(&workspace, bytes, extension).await
    } else {
        Vec::new()
    };
    let index = cascade_cli::vision::watch::index(&name, &watched, &transcript);
    Ok(VideoWatch {
        id,
        duration: watched.duration,
        width: watched.width,
        height: watched.height,
        shots: watched.shots.len(),
        frames: watched.frames.len(),
        decoded: watched.decoded,
        coded: watched.coded,
        sheets: watched.sheets.into_iter().map(Into::into).collect(),
        transcript,
        index,
    })
}

/// Denser frames of one span of a watched clip.
#[tauri::command(rename_all = "snake_case")]
pub async fn video_zoom(id: String, from: f64, to: f64, count: Option<usize>) -> Answer<VideoSheet> {
    if !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("unknown video".into());
    }
    let dir = video_cache(&ws()?);
    let file = std::fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_stem().and_then(|s| s.to_str()) == Some(id.as_str()))
        .ok_or("that video is no longer cached; add it again")?;
    let extension = file.extension().and_then(|e| e.to_str()).map(str::to_string);
    let sheet = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<cascade_cli::vision::watch::Sheet> {
        let data = std::fs::read(&file)?;
        cascade_cli::vision::watch::zoom(&data, extension.as_deref(), from, to, count.unwrap_or(16))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(fail)?;
    Ok(sheet.into())
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(&value[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The effort levels and thinking switch that mean something for `model`, so the effort menu shows only those.
#[tauri::command(async, rename_all = "snake_case")]
pub fn model_reasoning(model: String) -> Answer<cascade_cli::model::capability::Reasoning> {
    cascade_cli::model::adapter::reasoning(&ws()?, &model).map_err(fail)
}

/// Settings ▸ System: processor load, memory, the workspace's disk and the GPU, read natively.
#[tauri::command(async, rename_all = "snake_case")]
pub fn system_monitor() -> Answer<cascade_cli::hardware::Monitor> {
    Ok(cascade_cli::hardware::monitor(&ws()?))
}

#[derive(Serialize)]
pub struct SandboxStatus {
    level: security::level::Level,
    /// What High uses here, or why it cannot run.
    high: Result<&'static str, String>,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn sandbox_status() -> Answer<SandboxStatus> {
    Ok(SandboxStatus { level: security::level::Level::of(&ws()?), high: security::level::high_backend() })
}

/// High: the operating system isolates each command; Low: software checks before it runs as you.
#[tauri::command(async, rename_all = "snake_case")]
pub fn sandbox_set(level: security::level::Level) -> Answer<SandboxStatus> {
    let workspace = ws()?;
    let mut config = cascade_cli::config::load(&workspace).map_err(fail)?;
    config.sandbox = level;
    cascade_cli::config::save(&workspace, &config).map_err(fail)?;
    sandbox_status()
}

/// lwlaf:begin
/// This module's commands on LwLaF, called the same way the frontend calls them through Tauri.
///
/// Note:
///
/// lwlaf:end
///
/// Phone parity:
///
/// `git_init` and `git_clone` start a repository from the Source control page; clones go to `<workspace>/repos`. The git
/// commands work on the workspace repository, or the first one under `repos` when the workspace is not one.
/// `agent_sessions`, `agent_calls` and `agent_forget` back the Scade page.
pub(crate) fn lwlaf_commands(builder: lwlaf::Builder) -> lwlaf::Builder {
    use crate::host;
    builder
        .command("features_list", |_args, _app| host::reply(features_list()))
        .command("features_reset", |_args, _app| host::reply(features_reset()))
        .command("stats_summary", |args, _app| host::reply(stats_summary(host::arg::<Option<i64>>(&args, "days")?)))
        .command("stats_clear", |_args, _app| host::reply(stats_clear()))
        .command("debug_read", |args, _app| host::reply(debug_read(host::arg::<usize>(&args, "lines")?)))
        .command("debug_clear", |_args, _app| host::reply(debug_clear()))
        .command("artifact_list", |args, _app| host::reply(artifact_list(host::arg::<Option<String>>(&args, "chat")?)))
        .command("artifact_get", |args, _app| {
            host::reply(artifact_get(host::arg::<String>(&args, "id")?, host::arg::<Option<u32>>(&args, "version")?))
        })
        .command("artifact_create", |args, _app| {
            host::reply(artifact_create(
                host::arg::<Option<String>>(&args, "chat")?,
                host::arg::<String>(&args, "title")?,
                host::arg::<artifacts::Kind>(&args, "kind")?,
                host::arg::<Option<String>>(&args, "language")?,
                host::arg::<String>(&args, "content")?,
            ))
        })
        .command("artifact_update", |args, _app| {
            host::reply(artifact_update(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "content")?,
                host::arg::<String>(&args, "note")?,
            ))
        })
        .command("artifact_select", |args, _app| {
            host::reply(artifact_select(host::arg::<String>(&args, "id")?, host::arg::<u32>(&args, "version")?))
        })
        .command("artifact_rename", |args, _app| {
            host::reply(artifact_rename(host::arg::<String>(&args, "id")?, host::arg::<String>(&args, "title")?))
        })
        .command("artifact_delete", |args, _app| host::reply(artifact_delete(host::arg::<String>(&args, "id")?)))
        .command("skill_create", |args, _app| {
            host::reply(skill_create(
                host::arg::<skills::Skill>(&args, "skill")?,
                host::arg::<Option<String>>(&args, "model")?,
            ))
        })
        .command("skill_edit", |args, _app| {
            host::reply(skill_edit(
                host::arg::<String>(&args, "name")?,
                host::arg::<String>(&args, "instructions")?,
                host::arg::<Option<String>>(&args, "description")?,
                host::arg::<Option<String>>(&args, "model")?,
            ))
        })
        .command("skill_remove", |args, _app| host::reply(skill_remove(host::arg::<String>(&args, "name")?)))
        .command("skill_draft", |args, _app| {
            host::reply(host::block_on(skill_draft(
                host::arg::<String>(&args, "request")?,
                host::arg::<Option<String>>(&args, "model")?,
            )))
        })
        .command("session_rewind", |args, _app| {
            host::reply(session_rewind(
                host::arg::<String>(&args, "id")?,
                host::arg::<usize>(&args, "index")?,
                host::arg::<bool>(&args, "restore_files")?,
            ))
        })
        .command("changes_since", |args, _app| host::reply(changes_since(host::arg::<String>(&args, "restore_point")?)))
        .command("security_lockdown", |args, _app| host::reply(security_lockdown(host::arg::<bool>(&args, "on")?)))
        .command("audit_read", |args, _app| host::reply(audit_read(host::arg::<usize>(&args, "limit")?)))
        .command("restore_list", |_args, _app| host::reply(restore_list()))
        .command("restore_apply", |args, _app| host::reply(restore_apply(host::arg::<String>(&args, "id")?)))
        .command("restore_delete", |args, _app| host::reply(restore_delete(host::arg::<String>(&args, "id")?)))
        .command("auth_status", |_args, _app| host::reply(auth_status()))
        .command("auth_approve", |args, _app| host::reply(auth_approve(host::arg::<String>(&args, "fingerprint")?)))
        .command("auth_revoke", |_args, _app| host::reply(auth_revoke()))
        .command("connectors_list", |_args, _app| host::reply(connectors_list()))
        .command("connector_configure", |args, _app| {
            host::reply(connector_configure(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "name")?,
                host::arg::<String>(&args, "value")?,
            ))
        })
        .command("connector_enable", |args, _app| {
            host::reply(connector_enable(
                host::arg::<String>(&args, "id")?,
                host::arg::<Vec<String>>(&args, "abilities")?,
            ))
        })
        .command("connector_disable", |args, _app| host::reply(connector_disable(host::arg::<String>(&args, "id")?)))
        .command("connector_approval", |args, _app| {
            host::reply(connector_approval(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "ability")?,
                host::arg::<connectors::Approval>(&args, "approval")?,
            ))
        })
        .command("connector_revoke", |args, _app| host::reply(connector_revoke(host::arg::<String>(&args, "id")?)))
        .command("connector_invoke", |args, _app| {
            host::reply(host::block_on(connector_invoke(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "ability")?,
                host::arg::<Value>(&args, "input")?,
            )))
        })
        .command("connector_answer", |args, _app| {
            host::reply(host::block_on(connector_answer(
                host::arg::<String>(&args, "approval")?,
                host::arg::<bool>(&args, "allow")?,
            )))
        })
        .command("connector_undo", |args, _app| {
            host::reply(host::block_on(connector_undo(host::arg::<String>(&args, "record")?)))
        })
        .command("connector_history", |args, _app| {
            host::reply(connector_history(
                host::arg::<Option<String>>(&args, "id")?,
                host::arg::<usize>(&args, "limit")?,
            ))
        })
        .command("mcp_add", |args, _app| {
            host::reply(mcp_add(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "name")?,
                host::arg::<String>(&args, "description")?,
                host::arg::<connectors::mcp::Transport>(&args, "transport")?,
            ))
        })
        .command("mcp_presets", |_args, _app| host::json(mcp_presets()))
        .command("mcp_preset_icon", |args, _app| {
            host::reply(host::block_on(mcp_preset_icon(host::arg::<String>(&args, "id")?)))
        })
        .command("mcp_add_preset", |args, _app| {
            host::reply(mcp_add_preset(
                host::arg::<String>(&args, "id")?,
                host::arg::<Option<String>>(&args, "address")?,
            ))
        })
        .command("mcp_remove", |args, _app| host::reply(mcp_remove(host::arg::<String>(&args, "id")?)))
        .command("mcp_refresh", |args, _app| {
            host::reply(host::block_on(mcp_refresh(host::arg::<String>(&args, "id")?)))
        })
        .command("mcp_sign_out", |args, _app| host::reply(mcp_sign_out(host::arg::<String>(&args, "id")?)))
        .command("routines_list", |_args, _app| host::reply(routines_list()))
        .command("routine_draft", |args, _app| {
            host::reply(host::block_on(routine_draft(
                host::arg::<String>(&args, "request")?,
                host::arg::<Option<String>>(&args, "model")?,
            )))
        })
        .command("routine_runs", |args, _app| {
            host::reply(routine_runs(host::arg::<Option<String>>(&args, "id")?, host::arg::<usize>(&args, "limit")?))
        })
        .command("lookout_inbox", |_args, _app| host::reply(lookout_inbox()))
        .command("lookout_settings", |_args, _app| host::reply(lookout_settings()))
        .command("lookout_set_settings", |args, _app| {
            host::reply(lookout_set_settings(host::arg::<cascade_cli::lookout::Settings>(&args, "settings")?))
        })
        .command("lookout_dismiss", |args, _app| {
            host::reply(lookout_dismiss(host::arg::<String>(&args, "id")?, host::arg::<bool>(&args, "done")?))
        })
        .command("tags_settings", |_args, _app| host::reply(tags_settings()))
        .command("tags_set_settings", |args, _app| {
            host::reply(tags_set_settings(host::arg::<cascade_cli::tags::Settings>(&args, "settings")?))
        })
        .command("se_search", |args, _app| {
            host::reply(host::block_on(se_search(host::arg::<se::Query>(&args, "query")?)))
        })
        .command("se_overview", |args, _app| {
            host::reply(host::block_on(se_overview(
                host::arg::<se::Results>(&args, "results")?,
                host::arg::<Option<String>>(&args, "model")?,
            )))
        })
        .command("se_settings", |_args, _app| host::reply(se_settings()))
        .command("se_save_settings", |args, _app| {
            host::reply(se_save_settings(host::arg::<se::Settings>(&args, "settings")?))
        })
        .command("se_block_site", |args, _app| host::reply(se_block_site(host::arg::<String>(&args, "site")?)))
        .command("se_lists", |_args, _app| host::reply(se_lists()))
        .command("se_list_enabled", |args, _app| {
            host::reply(se_list_enabled(host::arg::<String>(&args, "id")?, host::arg::<bool>(&args, "on")?))
        })
        .command("shield_settings", |_args, _app| host::reply(shield_settings()))
        .command("shield_save", |args, _app| host::reply(shield_save(host::arg::<se::lists::Shield>(&args, "shield")?)))
        .command("se_custom_rules", |args, _app| host::reply(se_custom_rules(host::arg::<String>(&args, "rules")?)))
        .command("se_update_lists", |_args, _app| host::reply(host::block_on(se_update_lists())))
        .command("se_history", |args, _app| host::reply(se_history(host::arg::<usize>(&args, "limit")?)))
        .command("se_forget", |args, _app| host::reply(se_forget(host::arg::<Option<String>>(&args, "query")?)))
        .command("maps_places", |args, _app| {
            host::reply(host::block_on(maps_places(
                host::arg::<String>(&args, "query")?,
                host::arg::<Option<String>>(&args, "language")?,
            )))
        })
        .command("maps_route", |args, _app| {
            host::reply(host::block_on(maps_route(
                host::arg::<Vec<se::maps::Point>>(&args, "points")?,
                host::arg::<se::maps::Profile>(&args, "profile")?,
                host::arg::<String>(&args, "how")?,
            )))
        })
        .command("explore_access", |args, _app| {
            host::reply(explore_access(host::arg::<cascade_cli::explore::Vertical>(&args, "vertical")?))
        })
        .command("explore_allow", |args, _app| {
            host::reply(explore_allow(host::arg::<cascade_cli::explore::Vertical>(&args, "vertical")?))
        })
        .command("finance_markets", |args, _app| {
            host::reply(host::block_on(finance_markets(host::arg::<Option<String>>(&args, "base")?)))
        })
        .command("finance_quote", |args, _app| {
            host::reply(host::block_on(finance_quote(
                host::arg::<String>(&args, "symbol")?,
                host::arg::<String>(&args, "range")?,
            )))
        })
        .command("finance_search", |args, _app| {
            host::reply(host::block_on(finance_search(host::arg::<String>(&args, "query")?)))
        })
        .command("finance_book", |_args, _app| host::reply(finance_book()))
        .command("finance_holding_save", |args, _app| {
            host::reply(finance_holding_save(host::arg::<cascade_cli::portfolio::Holding>(&args, "holding")?))
        })
        .command("finance_holding_remove", |args, _app| {
            host::reply(finance_holding_remove(host::arg::<String>(&args, "id")?))
        })
        .command("finance_alert_save", |args, _app| {
            host::reply(finance_alert_save(host::arg::<cascade_cli::portfolio::Alert>(&args, "alert")?))
        })
        .command("finance_alert_remove", |args, _app| {
            host::reply(finance_alert_remove(host::arg::<String>(&args, "id")?))
        })
        .command("finance_alert_fired", |args, _app| {
            host::reply(finance_alert_fired(host::arg::<String>(&args, "id")?))
        })
        .command("finance_watchlist", |args, _app| {
            host::reply(finance_watchlist(host::arg::<Option<Vec<String>>>(&args, "list")?))
        })
        .command("health_search", |args, _app| {
            host::reply(host::block_on(health_search(host::arg::<String>(&args, "query")?)))
        })
        .command("academic_search", |args, _app| {
            host::reply(host::block_on(academic_search(
                host::arg::<String>(&args, "query")?,
                host::arg::<String>(&args, "source")?,
                host::arg::<cascade_cli::explore::Sort>(&args, "sort")?,
            )))
        })
        .command("patent_search", |args, _app| {
            host::reply(host::block_on(patent_search(
                host::arg::<String>(&args, "query")?,
                host::arg::<cascade_cli::explore::Sort>(&args, "sort")?,
            )))
        })
        .command("explore_overview", |args, _app| {
            host::reply(host::block_on(explore_overview(
                host::arg::<String>(&args, "question")?,
                host::arg::<Vec<cascade_cli::explore::Source>>(&args, "sources")?,
                host::arg::<Option<String>>(&args, "model")?,
                host::arg::<Option<String>>(&args, "space")?,
            )))
        })
        .command("spaces_get", |_args, _app| host::reply(spaces_get()))
        .command("spaces_set", |args, _app| {
            host::reply(spaces_set(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "instructions")?,
                host::arg::<bool>(&args, "in_chats")?,
            ))
        })
        .command("maps_local_regions", |_args, _app| host::reply(maps_local_regions()))
        .command("maps_local_remove", |args, _app| host::reply(maps_local_remove(host::arg::<String>(&args, "id")?)))
        .command("maps_local_view", |args, _app| {
            host::reply(host::block_on(maps_local_view(
                host::arg::<f64>(&args, "south")?,
                host::arg::<f64>(&args, "west")?,
                host::arg::<f64>(&args, "north")?,
                host::arg::<f64>(&args, "east")?,
                host::arg::<u32>(&args, "zoom")?,
            )))
        })
        .command("maps_local_places", |args, _app| {
            host::reply(host::block_on(maps_local_places(host::arg::<String>(&args, "query")?)))
        })
        .command("maps_local_route", |args, _app| {
            host::reply(host::block_on(maps_local_route(
                host::arg::<Vec<se::maps::Point>>(&args, "points")?,
                host::arg::<se::maps::Profile>(&args, "profile")?,
            )))
        })
        .command("maps_gpx", |args, _app| {
            host::reply(maps_gpx(
                host::arg::<Vec<se::maps::Point>>(&args, "points")?,
                host::arg::<se::maps::Profile>(&args, "profile")?,
                host::arg::<String>(&args, "name")?,
            ))
        })
        .command("lens_strip", |args, _app| host::reply(lens_strip(host::arg::<String>(&args, "image")?)))
        .command("lens_reverse", |args, _app| {
            host::reply(host::block_on(lens_reverse(
                host::arg::<String>(&args, "image")?,
                host::arg::<Vec<String>>(&args, "engines")?,
                host::arg::<bool>(&args, "confirmed")?,
            )))
        })
        .command("lens_hash", |args, _app| host::reply(host::block_on(lens_hash(host::arg::<String>(&args, "path")?))))
        .command("document_read", |args, _app| host::reply(document_read(host::arg::<String>(&args, "path")?)))
        .command("git_init", |_args, _app| host::reply(host::block_on(git_init())))
        .command("git_clone", |args, _app| {
            host::reply(host::block_on(git_clone(
                host::arg::<String>(&args, "url")?,
                host::arg::<String>(&args, "token")?,
            )))
        })
        .command("agent_sessions", |_args, _app| host::reply(Ok::<_, String>(agent_sessions())))
        .command("agent_calls", |args, _app| {
            host::reply(Ok::<_, String>(agent_calls(host::arg::<String>(&args, "id")?)))
        })
        .command("agent_forget", |_args, _app| {
            host::reply({
                agent_forget();
                Ok::<_, String>(())
            })
        })
        .command("git_status", |_args, _app| host::reply(host::block_on(git_status())))
        .command("git_diff", |args, _app| {
            host::reply(host::block_on(git_diff(
                host::arg::<bool>(&args, "staged")?,
                host::arg::<Option<String>>(&args, "path")?,
            )))
        })
        .command("git_log", |args, _app| {
            host::reply(host::block_on(git_log(
                host::arg::<usize>(&args, "limit")?,
                host::arg::<Option<String>>(&args, "path")?,
            )))
        })
        .command("minis_overview", |_args, _app| host::reply(host::block_on(minis_overview())))
        .command("minis_pull", |args, _app| {
            host::reply(host::block_on(minis_pull(host::arg::<String>(&args, "reference")?)))
        })
        .command("minis_convert", |args, _app| host::reply(minis_convert(host::arg::<String>(&args, "manifest")?)))
        .command("minis_apply", |args, _app| {
            host::reply(host::block_on(minis_apply(host::arg::<String>(&args, "manifest")?)))
        })
        .command("minis_stop", |args, _app| host::reply(minis_stop(host::arg::<String>(&args, "id")?)))
        .command("herd_list", |_args, _app| host::reply(herd_list()))
        .command("herd_detail", |args, _app| host::reply(herd_detail(host::arg::<String>(&args, "id")?)))
        .command("herd_start", |args, _app| {
            host::reply(host::block_on(herd_start(
                host::arg::<String>(&args, "agent")?,
                host::arg::<String>(&args, "task")?,
            )))
        })
        .command("herd_send", |args, _app| {
            host::reply(host::block_on(herd_send(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "message")?,
            )))
        })
        .command("herd_stop", |args, _app| host::reply(herd_stop(host::arg::<String>(&args, "id")?)))
        .command("herd_remove", |args, _app| host::reply(herd_remove(host::arg::<String>(&args, "id")?)))
        .command("git_graph", |args, _app| {
            host::reply(host::block_on(git_graph(host::arg::<Option<usize>>(&args, "limit")?)))
        })
        .command("git_show", |args, _app| host::reply(host::block_on(git_show(host::arg::<String>(&args, "id")?))))
        .command("git_branches", |_args, _app| host::reply(host::block_on(git_branches())))
        .command("git_switch", |args, _app| {
            host::reply(host::block_on(git_switch(
                host::arg::<String>(&args, "branch")?,
                host::arg::<bool>(&args, "create")?,
            )))
        })
        .command("git_stage", |args, _app| {
            host::reply(host::block_on(git_stage(host::arg::<Vec<String>>(&args, "paths")?)))
        })
        .command("git_unstage", |args, _app| {
            host::reply(host::block_on(git_unstage(host::arg::<Vec<String>>(&args, "paths")?)))
        })
        .command("git_commit", |args, _app| {
            host::reply(host::block_on(git_commit(
                host::arg::<String>(&args, "message")?,
                host::arg::<bool>(&args, "allow_secrets")?,
            )))
        })
        .command("git_message", |args, _app| {
            host::reply(host::block_on(git_message(host::arg::<Option<String>>(&args, "model")?)))
        })
        .command("git_remote", |args, _app| {
            host::reply(host::block_on(git_remote(
                host::arg::<String>(&args, "action")?,
                host::arg::<String>(&args, "remote")?,
                host::arg::<Option<String>>(&args, "branch")?,
            )))
        })
        .command("voice_settings", |_args, _app| host::reply(voice_settings()))
        .command("voice_save", |args, _app| host::reply(voice_save(host::arg::<voice::Settings>(&args, "settings")?)))
        .command("voice_speak", |args, _app| {
            host::reply(host::block_on(voice_speak(host::arg::<String>(&args, "text")?)))
        })
        .command("voice_transcribe", |args, _app| {
            host::reply(host::block_on(voice_transcribe(
                host::arg::<String>(&args, "data")?,
                host::arg::<String>(&args, "media_type")?,
            )))
        })
        .command("voice_builtin", |args, _app| {
            host::reply(host::block_on(voice_builtin(host::arg::<bool>(&args, "start")?)))
        })
        .command("voice_voices", |_args, _app| host::reply(host::block_on(voice_voices())))
        .command("voice_chime", |args, _app| host::reply(voice_chime(host::arg::<voice::Chime>(&args, "kind")?)))
        .command("gateway_keys", |_args, _app| host::reply(gateway_keys()))
        .command("gateway_create_key", |args, _app| {
            host::reply(gateway_create_key(
                host::arg::<String>(&args, "label")?,
                host::arg::<gateway::Scopes>(&args, "scopes")?,
                host::arg::<gateway::Limits>(&args, "limits")?,
            ))
        })
        .command("gateway_update_key", |args, _app| {
            host::reply(gateway_update_key(
                host::arg::<String>(&args, "id")?,
                host::arg::<Option<String>>(&args, "label")?,
                host::arg::<gateway::Scopes>(&args, "scopes")?,
                host::arg::<gateway::Limits>(&args, "limits")?,
            ))
        })
        .command("gateway_revoke", |args, _app| host::reply(gateway_revoke(host::arg::<String>(&args, "id")?)))
        .command("gateway_delete", |args, _app| host::reply(gateway_delete(host::arg::<String>(&args, "id")?)))
        .command("gateway_forget_client", |args, _app| {
            host::reply(gateway_forget_client(
                host::arg::<String>(&args, "key")?,
                host::arg::<String>(&args, "client")?,
            ))
        })
        .command("gateway_routers", |_args, _app| host::reply(gateway_routers()))
        .command("gateway_set_routers", |args, _app| {
            host::reply(gateway_set_routers(host::arg::<Vec<gateway::Router>>(&args, "routers")?))
        })
        .command("gateway_billing", |_args, _app| host::reply(gateway_billing()))
        .command("gateway_set_billing", |args, _app| {
            host::reply(gateway_set_billing(host::arg::<gateway::Billing>(&args, "billing")?))
        })
        .command("gateway_totals", |args, _app| {
            host::reply(gateway_totals(host::arg::<Option<String>>(&args, "key")?, host::arg::<i64>(&args, "days")?))
        })
        .command("loaded_models", |_args, _app| host::reply(loaded_models()))
        .command("unload_model", |_args, _app| host::reply(unload_model()))
        .command("notebooks_list", |_args, _app| host::reply(notebooks_list()))
        .command("notebook_create", |args, _app| host::reply(notebook_create(host::arg::<String>(&args, "title")?)))
        .command("notebook_get", |args, _app| host::reply(notebook_get(host::arg::<String>(&args, "id")?)))
        .command("notebook_rename", |args, _app| {
            host::reply(notebook_rename(host::arg::<String>(&args, "id")?, host::arg::<String>(&args, "title")?))
        })
        .command("notebook_delete", |args, _app| host::reply(notebook_delete(host::arg::<String>(&args, "id")?)))
        .command("notebook_add_document", |args, _app| {
            host::reply(notebook_add_document(host::arg::<String>(&args, "id")?, host::arg::<String>(&args, "path")?))
        })
        .command("notebook_add_web", |args, _app| {
            host::reply(host::block_on(notebook_add_web(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "url")?,
            )))
        })
        .command("notebook_add_text", |args, _app| {
            host::reply(notebook_add_text(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "title")?,
                host::arg::<String>(&args, "text")?,
            ))
        })
        .command("notebook_add_chat", |args, _app| {
            host::reply(notebook_add_chat(host::arg::<String>(&args, "id")?, host::arg::<String>(&args, "session")?))
        })
        .command("notebook_source", |args, _app| {
            host::reply(notebook_source(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "source")?,
                host::arg::<Option<bool>>(&args, "enabled")?,
                host::arg::<Option<bool>>(&args, "remove")?,
            ))
        })
        .command("notebook_source_text", |args, _app| {
            host::reply(notebook_source_text(host::arg::<String>(&args, "id")?, host::arg::<String>(&args, "source")?))
        })
        .command("notebook_ask", |args, _app| {
            host::reply(host::block_on(notebook_ask(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "question")?,
                host::arg::<Option<String>>(&args, "model")?,
            )))
        })
        .command("notebook_generate", |args, _app| {
            host::reply(host::block_on(notebook_generate(
                host::arg::<String>(&args, "id")?,
                host::arg::<notebooks::Output>(&args, "output")?,
                host::arg::<Option<String>>(&args, "model")?,
            )))
        })
        .command("notebook_audio", |args, _app| {
            host::reply(host::block_on(notebook_audio(
                host::arg::<String>(&args, "id")?,
                host::arg::<Option<String>>(&args, "model")?,
            )))
        })
        .command("notebook_note", |args, _app| {
            host::reply(notebook_note(
                host::arg::<String>(&args, "id")?,
                host::arg::<Option<String>>(&args, "title")?,
                host::arg::<Option<String>>(&args, "text")?,
                host::arg::<Option<String>>(&args, "remove")?,
            ))
        })
        .command("scrapbox_list", |_args, _app| host::reply(scrapbox_list()))
        .command("ideas_list", |_args, _app| host::reply(ideas_list()))
        .command("scrapbox_page", |args, _app| host::reply(scrapbox_page(host::arg::<String>(&args, "title")?)))
        .command("scrapbox_put", |args, _app| {
            host::reply(scrapbox_put(host::arg::<String>(&args, "title")?, host::arg::<String>(&args, "text")?))
        })
        .command("scrapbox_rename", |args, _app| {
            host::reply(scrapbox_rename(
                host::arg::<String>(&args, "from")?,
                host::arg::<String>(&args, "to")?,
                host::arg::<bool>(&args, "update_links")?,
            ))
        })
        .command("scrapbox_delete", |args, _app| host::reply(scrapbox_delete(host::arg::<String>(&args, "title")?)))
        .command("scrapbox_pin", |args, _app| {
            host::reply(scrapbox_pin(host::arg::<String>(&args, "title")?, host::arg::<bool>(&args, "pinned")?))
        })
        .command("scrapbox_search", |args, _app| {
            host::reply(scrapbox_search(host::arg::<String>(&args, "query")?, host::arg::<usize>(&args, "limit")?))
        })
        .command("media_chart", |args, _app| host::reply(media_chart(host::arg::<media::Chart>(&args, "chart")?)))
        .command("media_image", |args, _app| {
            host::reply(media_image(
                host::arg::<String>(&args, "data")?,
                host::arg::<Vec<media::ImageOp>>(&args, "ops")?,
                host::arg::<media::ImageOut>(&args, "out")?,
            ))
        })
        .command("media_audio", |args, _app| {
            host::reply(media_audio(
                host::arg::<String>(&args, "data")?,
                host::arg::<Vec<media::AudioOp>>(&args, "ops")?,
                host::arg::<Option<usize>>(&args, "buckets")?,
            ))
        })
        .command("media_video", |args, _app| {
            host::reply(host::block_on(media_video(
                host::arg::<String>(&args, "folder")?,
                host::arg::<String>(&args, "input")?,
                host::arg::<String>(&args, "output")?,
                host::arg::<media::VideoOp>(&args, "op")?,
            )))
        })
        .command("graph_status", |_args, _app| host::reply(host::block_on(graph_status())))
        .command("graph_find", |args, _app| {
            host::reply(host::block_on(graph_find(
                host::arg::<String>(&args, "question")?,
                host::arg::<Option<usize>>(&args, "limit")?,
            )))
        })
        .command("graph_api", |args, _app| host::reply(host::block_on(graph_api(host::arg::<String>(&args, "path")?))))
        .command("graph_trace", |args, _app| {
            host::reply(host::block_on(graph_trace(
                host::arg::<String>(&args, "symbol")?,
                host::arg::<codegraph::Direction>(&args, "direction")?,
                host::arg::<Option<usize>>(&args, "depth")?,
            )))
        })
        .command("graph_grep", |args, _app| {
            host::reply(host::block_on(graph_grep(
                host::arg::<String>(&args, "pattern")?,
                host::arg::<Option<usize>>(&args, "limit")?,
            )))
        })
        .command("graph_map", |args, _app| {
            host::reply(host::block_on(graph_map(host::arg::<Option<usize>>(&args, "tokens")?)))
        })
        .command("graph_impact", |args, _app| {
            host::reply(host::block_on(graph_impact(host::arg::<Option<Vec<String>>>(&args, "paths")?)))
        })
        .command("graph_view", |args, _app| {
            host::reply(host::block_on(graph_view(host::arg::<Option<usize>>(&args, "limit")?)))
        })
        .command("graph_summarize", |args, _app| {
            host::reply(host::block_on(graph_summarize(
                host::arg::<Option<String>>(&args, "model")?,
                host::arg::<bool>(&args, "allow_cloud")?,
                host::arg::<Option<usize>>(&args, "limit")?,
            )))
        })
        .command("graph_clear", |_args, _app| host::reply(graph_clear()))
        .command("mods_list", |_args, _app| host::reply(mods_list()))
        .command("mods_install", |args, _app| host::reply(mods_install(host::arg::<String>(&args, "path")?)))
        .command("mods_remove", |args, _app| host::reply(mods_remove(host::arg::<String>(&args, "id")?)))
        .command("mods_set", |args, _app| {
            host::reply(mods_set(host::arg::<String>(&args, "id")?, host::arg::<bool>(&args, "on")?))
        })
        .command("mods_theme", |args, _app| host::reply(mods_theme(host::arg::<String>(&args, "name")?)))
        .command("mods_template", |_args, _app| host::reply(mods_template()))
        .command("mcp_set_limits", |args, _app| {
            host::reply(mcp_set_limits(
                host::arg::<String>(&args, "id")?,
                host::arg::<cascade_cli::security::job::Limits>(&args, "limits")?,
            ))
        })
        .command("firewall_set", |args, _app| {
            host::reply(firewall_set(
                host::arg::<Vec<cascade_cli::network::firewall::Rule>>(&args, "rules")?,
                host::arg::<bool>(&args, "block_trackers")?,
            ))
        })
        .command("firewall_get", |_args, _app| host::reply(firewall_get()))
        .command("firewall_log", |_args, _app| host::json(firewall_log()))
        .command("firewall_clear_log", |_args, _app| {
            firewall_clear_log();
            Ok(serde_json::Value::Null)
        })
        .command("health_data", |args, _app| host::reply(health_data(host::arg::<usize>(&args, "days")?)))
        .command("health_forget", |_args, _app| host::reply(health_forget()))
        .command("finance_paper_create", |args, _app| {
            host::reply(finance_paper_create(host::arg::<String>(&args, "name")?, host::arg::<f64>(&args, "cash")?))
        })
        .command("finance_paper_remove", |args, _app| {
            host::reply(finance_paper_remove(host::arg::<String>(&args, "id")?))
        })
        .command("finance_paper_order", |args, _app| {
            host::reply(host::block_on(finance_paper_order(
                host::arg::<String>(&args, "account")?,
                host::arg::<String>(&args, "symbol")?,
                host::arg::<String>(&args, "side")?,
                host::arg::<f64>(&args, "quantity")?,
            )))
        })
        .command("finance_paper_value", |args, _app| {
            host::reply(host::block_on(finance_paper_value(host::arg::<String>(&args, "account")?)))
        })
        .command("finance_binance", |args, _app| {
            host::reply(host::block_on(finance_binance(host::arg::<bool>(&args, "import")?)))
        })
        .command("coding_agents", |_args, _app| host::reply(coding_agents()))
        .command("terminal_open", |args, _app| {
            host::reply(terminal_open(host::arg::<Option<String>>(&args, "folder")?))
        })
        .command("ide_open", |args, _app| host::reply(ide_open(host::arg::<Option<String>>(&args, "folder")?)))
        .command("editor_status", |_args, _app| host::json(editor_status()))
        .command("editor_open", |args, _app| {
            host::reply(editor_open(
                host::arg::<Option<String>>(&args, "app")?,
                host::arg::<Vec<String>>(&args, "files")?,
            ))
        })
        .command("video_zoom", |args, _app| {
            host::reply(host::block_on(video_zoom(
                host::arg::<String>(&args, "id")?,
                host::arg::<f64>(&args, "from")?,
                host::arg::<f64>(&args, "to")?,
                host::arg::<Option<usize>>(&args, "count")?,
            )))
        })
        .command("model_reasoning", |args, _app| host::reply(model_reasoning(host::arg::<String>(&args, "model")?)))
        .command("system_monitor", |_args, _app| host::reply(system_monitor()))
        .command("sandbox_status", |_args, _app| host::reply(sandbox_status()))
        .command("sandbox_set", |args, _app| {
            host::reply(sandbox_set(host::arg::<security::level::Level>(&args, "level")?))
        })
}
