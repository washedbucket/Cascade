//! The model hub's commands: provider accounts and keys, Hugging Face search, files and downloads, the account token,
//! and opening models already on disk.

use crate::turns::workspace;
use cascade_cli::api;
use cascade_cli::model::{self, hub};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

pub const DOWNLOAD_EVENT: &str = "cascade://download";
/// The providers Settings lists, in order: the free pseudo-provider first, then the presets, then a custom endpoint.
const DESIGN_PROVIDERS: &[&str] = &[
    api::FREE,
    "openai",
    "anthropic",
    "google",
    "mistral",
    "deepseek",
    "openrouter",
    "kilo",
    "pollinations",
    "orcarouter",
    "tokenrouter",
    "huggingface",
    "github",
    "groq",
    "together",
    "fireworks",
    "xai",
    "cerebras",
    "perplexity",
    "deepinfra",
    "nvidia",
    "moonshot",
    "zai",
    "qwen",
    "minimax",
    "cohere",
    "sambanova",
    "nebius",
    "novita",
    "hyperbolic",
    "siliconflow",
    "chutes",
    "elevenlabs",
    "custom",
];

static DOWNLOADS: Mutex<Option<HashMap<String, Arc<AtomicBool>>>> = Mutex::new(None);

fn text(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[derive(Debug, Serialize)]
pub struct ProviderState {
    pub id: String,
    pub connected: bool,
    pub configured: bool,
    pub base_url: Option<String>,
    pub default_model: Option<String>,
    pub key_from_environment: bool,
    pub has_key: bool,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn provider_states() -> Result<Vec<ProviderState>, String> {
    let workspace = workspace().map_err(text)?;
    let store = api::load(&workspace).map_err(text)?;
    Ok(DESIGN_PROVIDERS
        .iter()
        .map(|id| {
            let spec = store.providers.get(*id);
            let key_from_environment = spec
                .and_then(|s| s.api_key_env.as_ref())
                .is_some_and(|name| std::env::var(name).is_ok_and(|v| !v.trim().is_empty()));
            ProviderState {
                id: id.to_string(),
                // The free pseudo-provider and the keyless gateways answer without a key.
                connected: *id == api::FREE || api::keyless(id) || api::has_key(&workspace, id) || key_from_environment,
                configured: *id == api::FREE || spec.is_some_and(|s| s.enabled),
                base_url: spec.map(|s| s.base_url.clone()),
                default_model: spec.and_then(|s| s.default_model.clone()),
                key_from_environment,
                has_key: api::has_key(&workspace, id),
            }
        })
        .collect())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn save_provider(
    id: String,
    key: String,
    base_url: Option<String>,
    default_model: Option<String>,
) -> Result<(), String> {
    let workspace = workspace().map_err(text)?;
    let (kind, base) = match api::preset(&id) {
        Some((kind, base)) => (kind, base.to_string()),
        None if id == "custom" => (
            api::ProviderKind::OpenAICompatible,
            base_url.clone().filter(|b| !b.trim().is_empty()).ok_or("a custom provider needs a base URL")?,
        ),
        None => return Err(format!("unknown provider: {id}")),
    };
    let existing = api::load(&workspace).map_err(text)?.providers.get(&id).cloned();
    let input = api::ProviderInput {
        id: id.clone(),
        kind,
        base_url: base,
        api_key_env: existing.as_ref().and_then(|s| s.api_key_env.clone()),
        default_model: default_model.or_else(|| existing.and_then(|s| s.default_model)),
    };
    api::upsert(&workspace, input, false).map_err(text)?;
    if !key.trim().is_empty() {
        api::set_key(&workspace, &id, &key).map_err(text)?;
    }
    Ok(())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn provider_key(id: String) -> Result<Option<String>, String> {
    let workspace = workspace().map_err(text)?;
    Ok(api::key(&workspace, &id).map_err(text)?.map(|key| key.to_string()))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn remove_provider(id: String) -> Result<(), String> {
    let workspace = workspace().map_err(text)?;
    api::remove_key(&workspace, &id).map_err(text)?;
    let mut store = api::load(&workspace).map_err(text)?;
    if let Some(spec) = store.providers.get_mut(&id)
        && api::preset(&id).is_none_or(|_| !matches!(id.as_str(), "openai" | "anthropic"))
    {
        spec.enabled = false;
    }
    api::save(&workspace, &store).map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn provider_models(id: String) -> Result<Vec<String>, String> {
    let workspace = workspace().map_err(text)?;
    let mut names = api::models(&workspace, Some(&id)).await.map_err(text)?;
    names.sort();
    names.truncate(200);
    Ok(names)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn hub_search(
    query: String,
    task: String,
    format: String,
    sort: String,
) -> Result<Vec<hub::HubModel>, String> {
    let workspace = workspace().map_err(text)?;
    hub::search(&workspace, &query, &task, &format, &sort).await.map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn hub_files(repo: String) -> Result<Vec<hub::HubFile>, String> {
    let workspace = workspace().map_err(text)?;
    hub::files(&workspace, &repo).await.map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn hub_readme(repo: String) -> Result<String, String> {
    let workspace = workspace().map_err(text)?;
    hub::readme(&workspace, &repo).await.map_err(text)
}

/// The Hugging Face account the stored token belongs to, or `None` without a token.
#[tauri::command(rename_all = "snake_case")]
pub async fn hub_account() -> Result<Option<String>, String> {
    let workspace = workspace().map_err(text)?;
    hub::whoami(&workspace).await.map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_hub_token(token: Option<String>) -> Result<Option<String>, String> {
    let workspace = workspace().map_err(text)?;
    hub::set_token(&workspace, token.as_deref()).map_err(text)?;
    hub::whoami(&workspace).await.map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn hub_avatar(owner: String) -> Result<Option<String>, String> {
    let workspace = workspace().map_err(text)?;
    hub::avatar(&workspace, &owner).await.map_err(text)
}

#[derive(Debug, Clone, Serialize)]
struct DownloadEvent {
    id: String,
    kind: &'static str,
    written: u64,
    total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[tauri::command(rename_all = "snake_case")]
pub fn download_model(app: AppHandle, repo: String, file: String, save_as: Option<String>) -> Result<String, String> {
    let workspace = workspace().map_err(text)?;
    let url = hub::download_url(&repo, &file).map_err(text)?;
    let id = format!("{repo}/{file}");
    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut downloads = DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner());
        let map = downloads.get_or_insert_with(HashMap::new);
        if map.contains_key(&id) {
            return Err(format!("{file} is already downloading"));
        }
        map.insert(id.clone(), flag.clone());
    }
    // A pack may rename a file whose own name says nothing (`unsloth.Q4_K_M.gguf`, `model.safetensors`).
    let name = save_as
        .filter(|n| !n.is_empty() && !n.contains(['/', '\\']))
        .unwrap_or_else(|| file.rsplit('/').next().unwrap_or(&file).to_string());
    let progress_app = app.clone();
    let progress_id = id.clone();
    let watch = model::Watch {
        progress: Some(Arc::new(move |written, total| {
            let _ = progress_app.emit(
                DOWNLOAD_EVENT,
                DownloadEvent { id: progress_id.clone(), kind: "progress", written, total, path: None, error: None },
            );
        })),
        cancel: Some(flag),
    };
    let task_id = id.clone();
    tauri::async_runtime::spawn(async move {
        let result = model::install_watched(&workspace, url.as_str(), Some(&name), None, &watch).await;
        DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|map| map.remove(&task_id));
        let event = match result {
            Ok(path) => DownloadEvent {
                id: task_id,
                kind: "done",
                written: 0,
                total: None,
                path: Some(path.display().to_string()),
                error: None,
            },
            Err(error) => DownloadEvent {
                id: task_id,
                kind: "error",
                written: 0,
                total: None,
                path: None,
                error: Some(format!("{error:#}")),
            },
        };
        let _ = app.emit(DOWNLOAD_EVENT, event);
    });
    Ok(id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cancel_download(id: String) -> bool {
    let downloads = DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner());
    match downloads.as_ref().and_then(|map| map.get(&id)) {
        Some(flag) => {
            flag.store(true, Ordering::Relaxed);
            true
        }
        None => false,
    }
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn local_models() -> Result<Vec<model::ModelInfo>, String> {
    let workspace = workspace().map_err(text)?;
    Ok(crate::turns::local_models(&workspace))
}

#[derive(Debug, Serialize)]
pub struct FoldersView {
    pub auto_detect: bool,
    pub folders: Vec<model::folders::FolderState>,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn model_folders() -> Result<FoldersView, String> {
    let workspace = workspace().map_err(text)?;
    Ok(FoldersView {
        auto_detect: model::folders::load(&workspace).auto_detect,
        folders: model::folders::states(&workspace),
    })
}

/// Opens models that are already on disk: a folder (searched a few levels deep) or a single GGUF/safetensors file.
/// Nothing is copied or downloaded again.
#[tauri::command(async, rename_all = "snake_case")]
pub fn add_model_folder(path: String) -> Result<Vec<model::ModelInfo>, String> {
    let workspace = workspace().map_err(text)?;
    model::folders::add(&workspace, std::path::Path::new(&path)).map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn remove_model_folder(path: String) -> Result<(), String> {
    let workspace = workspace().map_err(text)?;
    model::folders::remove(&workspace, std::path::Path::new(&path)).map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn set_model_autodetect(on: bool) -> Result<(), String> {
    let workspace = workspace().map_err(text)?;
    model::folders::set_auto_detect(&workspace, on).map_err(text)
}

#[derive(Debug, Serialize)]
pub struct ArenaAnswer {
    pub model: String,
    pub text: String,
    pub seconds: f32,
    pub words_per_second: f32,
}

/// Model Arena: one prompt to one model, timed, without creating a chat. The page sends the same prompt to two
/// models side by side.
#[tauri::command(rename_all = "snake_case")]
pub async fn arena_ask(model: String, prompt: String, system: Option<String>) -> Result<ArenaAnswer, String> {
    let workspace = workspace().map_err(text)?;
    let start = std::time::Instant::now();
    let reply = cascade_cli::model::adapter::complete(&workspace, &model, system.as_deref().unwrap_or(""), &prompt)
        .await
        .map_err(text)?;
    let seconds = start.elapsed().as_secs_f32();
    let words = reply.split_whitespace().count() as f32;
    Ok(ArenaAnswer { model, words_per_second: if seconds > 0.0 { words / seconds } else { 0.0 }, text: reply, seconds })
}

/// Export: GGUF (f16, q8_0, q4_0) or Hugging Face safetensors (f16), for llama.cpp, LM Studio, Ollama or vLLM.
#[tauri::command(async, rename_all = "snake_case")]
pub fn model_export(model: String, output: String, format: String) -> Result<String, String> {
    let path = cascade_cli::train::agent::export(std::path::Path::new(&model), std::path::Path::new(&output), &format)
        .map_err(text)?;
    Ok(path.display().to_string())
}

#[derive(Debug, Clone, Serialize)]
struct RecipeEvent {
    done: usize,
    total: usize,
    pairs: usize,
    file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    finished: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

const RECIPE_PROMPT: &str = "Write question-and-answer pairs that teach the content of the passage below. Each question must be answerable from the passage alone; answers must be complete, correct and written in the passage's language. Return only JSON lines, one per pair, each exactly {\"prompt\": \"...\", \"response\": \"...\"}.";

/// Data Recipes: turns documents (PDF, DOCX, PPTX, XLSX, CSV, JSON, Markdown, HTML, text) into a training set.
/// Each document is split into passages and a model writes question-and-answer pairs from each one ("qa"), or the
/// passages are kept as plain text for continued pretraining ("text"). Output is JSONL that Train reads directly.
#[tauri::command(async, rename_all = "snake_case")]
pub fn data_recipe(
    app: AppHandle,
    files: Vec<String>,
    output: String,
    model: Option<String>,
    mode: String,
    pairs: Option<usize>,
    chunk_chars: Option<usize>,
) -> Result<(), String> {
    let workspace = workspace().map_err(text)?;
    let chunk = chunk_chars.unwrap_or(3000).clamp(500, 20000);
    let pairs = pairs.unwrap_or(4).clamp(1, 20);
    let mut passages: Vec<(String, String)> = Vec::new();
    for f in &files {
        let doc = cascade_cli::documents::read(std::path::Path::new(f)).map_err(text)?;
        let body = doc.text();
        let mut cur = String::new();
        for para in body.split("\n\n") {
            if cur.len() + para.len() > chunk && !cur.is_empty() {
                passages.push((doc.name.clone(), std::mem::take(&mut cur)));
            }
            cur.push_str(para);
            cur.push_str("\n\n");
        }
        if !cur.trim().is_empty() {
            passages.push((doc.name.clone(), cur));
        }
    }
    if passages.is_empty() {
        return Err("no text found in those files".into());
    }
    if mode == "qa" && model.as_deref().is_none_or(|m| m.trim().is_empty()) {
        return Err("question-and-answer recipes need a model to write the pairs".into());
    }
    tauri::async_runtime::spawn(async move {
        use std::io::Write;
        let total = passages.len();
        let mut written = 0usize;
        let result: anyhow::Result<()> = async {
            let mut out = std::io::BufWriter::new(std::fs::File::create(&output)?);
            for (i, (name, passage)) in passages.iter().enumerate() {
                if mode == "qa" {
                    let prompt = format!("{RECIPE_PROMPT}\nWrite {pairs} pairs.\n\nPassage from {name}:\n{passage}");
                    let reply = cascade_cli::model::adapter::complete(
                        &workspace,
                        model.as_deref().unwrap_or_default(),
                        "",
                        &prompt,
                    )
                    .await?;
                    for line in reply.lines() {
                        let line = line.trim().trim_start_matches("```json").trim_start_matches("```").trim();
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line)
                            && v.get("prompt").and_then(|x| x.as_str()).is_some_and(|x| !x.trim().is_empty())
                            && v.get("response").and_then(|x| x.as_str()).is_some_and(|x| !x.trim().is_empty())
                        {
                            writeln!(out, "{}", serde_json::json!({"prompt": v["prompt"], "response": v["response"]}))?;
                            written += 1;
                        }
                    }
                } else {
                    writeln!(out, "{}", serde_json::json!({"text": passage.trim()}))?;
                    written += 1;
                }
                let _ = app.emit(
                    "cascade://recipe",
                    RecipeEvent { done: i + 1, total, pairs: written, file: name.clone(), finished: None, error: None },
                );
            }
            out.flush()?;
            Ok(())
        }
        .await;
        let event = match result {
            Ok(()) => RecipeEvent {
                done: total,
                total,
                pairs: written,
                file: String::new(),
                finished: Some(output.clone()),
                error: None,
            },
            Err(e) => RecipeEvent {
                done: 0,
                total,
                pairs: written,
                file: String::new(),
                finished: None,
                error: Some(format!("{e:#}")),
            },
        };
        let _ = app.emit("cascade://recipe", event);
    });
    Ok(())
}

static SYNTH_STOP: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Serialize)]
struct SynthEvent {
    #[serde(flatten)]
    progress: cascade_cli::recipes::Progress,
    #[serde(skip_serializing_if = "Option::is_none")]
    finished: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// A few rows of a synthetic recipe, to check it before making the whole set.
#[tauri::command(rename_all = "snake_case")]
pub async fn synth_preview(
    recipe: cascade_cli::recipes::Recipe,
    rows: Option<usize>,
) -> Result<Vec<serde_json::Value>, String> {
    let workspace = workspace().map_err(text)?;
    cascade_cli::recipes::preview(&workspace, &recipe, rows.unwrap_or(3)).await.map_err(text)
}

/// Makes a synthetic dataset in the background; progress comes as `cascade://synth` events.
#[tauri::command(rename_all = "snake_case")]
pub fn synth_run(app: AppHandle, recipe: cascade_cli::recipes::Recipe, output: String) -> Result<(), String> {
    let workspace = workspace().map_err(text)?;
    cascade_cli::recipes::validate(&recipe).map_err(text)?;
    SYNTH_STOP.store(false, Ordering::Relaxed);
    tauri::async_runtime::spawn(async move {
        let path = std::path::PathBuf::from(&output);
        let progress_app = app.clone();
        let result = cascade_cli::recipes::run(&workspace, &recipe, &path, &SYNTH_STOP, |p| {
            let _ =
                progress_app.emit("cascade://synth", SynthEvent { progress: p.clone(), finished: None, error: None });
        })
        .await;
        let event = match result {
            Ok(p) => SynthEvent { progress: p, finished: Some(output), error: None },
            Err(e) => SynthEvent { progress: Default::default(), finished: None, error: Some(format!("{e:#}")) },
        };
        let _ = app.emit("cascade://synth", event);
    });
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn synth_stop() {
    SYNTH_STOP.store(true, Ordering::Relaxed);
}

/// Native picker for Studio pages: a folder, one file or several files (``kind`` = "folder", "file", "files"),
/// or a place to save (``kind`` = "save").
#[tauri::command(rename_all = "snake_case")]
pub async fn pick_path(
    app: AppHandle,
    kind: String,
    title: Option<String>,
    filter_name: Option<String>,
    extensions: Option<Vec<String>>,
) -> Result<Vec<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let mut picker = app.dialog().file().set_title(title.unwrap_or_else(|| "Choose".into()));
    if let Some(ext) = extensions.as_ref().filter(|e| !e.is_empty()) {
        let refs: Vec<&str> = ext.iter().map(String::as_str).collect();
        picker = picker.add_filter(filter_name.unwrap_or_else(|| "Files".into()), &refs);
    }
    let picked = tauri::async_runtime::spawn_blocking(move || match kind.as_str() {
        "folder" => crate::pick_folder(picker).into_iter().collect::<Vec<_>>(),
        "files" => picker.blocking_pick_files().unwrap_or_default(),
        "save" => picker.blocking_save_file().into_iter().collect(),
        _ => picker.blocking_pick_file().into_iter().collect(),
    })
    .await
    .map_err(|e| e.to_string())?;
    picked
        .into_iter()
        .map(|p| p.into_path().map(|p| p.to_string_lossy().into_owned()).map_err(|e| e.to_string()))
        .collect()
}

static LAUNCH_OPENED: Mutex<Option<Vec<String>>> = Mutex::new(None);

/// "Open with Cascade" on a model file or folder (the installer adds it to Explorer): ``cascade-desktop.exe --models <path>`` or
/// ``cascade-desktop.exe <file.gguf>``. The path is registered as a model folder before the window loads.
pub fn open_from_args(args: Vec<String>) {
    let mut paths = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let p = if a == "--models" {
            it.next()
        } else if a.starts_with('-') {
            None
        } else {
            Some(a)
        };
        let Some(p) = p else { continue };
        let path = std::path::PathBuf::from(&p);
        let model_file = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("gguf") || e.eq_ignore_ascii_case("safetensors"));
        if path.is_dir() || (path.is_file() && model_file) {
            paths.push(p);
        }
    }
    if paths.is_empty() {
        return;
    }
    let Ok(workspace) = workspace() else { return };
    let opened: Vec<String> =
        paths.into_iter().filter(|p| model::folders::add(&workspace, std::path::Path::new(p)).is_ok()).collect();
    *LAUNCH_OPENED.lock().unwrap_or_else(|e| e.into_inner()) = Some(opened);
}

/// Paths Cascade was opened with (once): the Studio page shows them in Models.
#[tauri::command(rename_all = "snake_case")]
pub fn launch_intent() -> Vec<String> {
    LAUNCH_OPENED.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default()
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
        .command("provider_states", |_args, _app| host::reply(provider_states()))
        .command("save_provider", |args, _app| {
            host::reply(save_provider(
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "key")?,
                host::arg::<Option<String>>(&args, "base_url")?,
                host::arg::<Option<String>>(&args, "default_model")?,
            ))
        })
        .command("provider_key", |args, _app| host::reply(provider_key(host::arg::<String>(&args, "id")?)))
        .command("remove_provider", |args, _app| host::reply(remove_provider(host::arg::<String>(&args, "id")?)))
        .command("provider_models", |args, _app| {
            host::reply(host::block_on(provider_models(host::arg::<String>(&args, "id")?)))
        })
        .command("hub_search", |args, _app| {
            host::reply(host::block_on(hub_search(
                host::arg::<String>(&args, "query")?,
                host::arg::<String>(&args, "task")?,
                host::arg::<String>(&args, "format")?,
                host::arg::<String>(&args, "sort")?,
            )))
        })
        .command("hub_files", |args, _app| host::reply(host::block_on(hub_files(host::arg::<String>(&args, "repo")?))))
        .command("hub_readme", |args, _app| {
            host::reply(host::block_on(hub_readme(host::arg::<String>(&args, "repo")?)))
        })
        .command("hub_account", |_args, _app| host::reply(host::block_on(hub_account())))
        .command("set_hub_token", |args, _app| {
            host::reply(host::block_on(set_hub_token(host::arg::<Option<String>>(&args, "token")?)))
        })
        .command("hub_avatar", |args, _app| {
            host::reply(host::block_on(hub_avatar(host::arg::<String>(&args, "owner")?)))
        })
        .command("cancel_download", |args, _app| host::json(cancel_download(host::arg::<String>(&args, "id")?)))
        .command("local_models", |_args, _app| host::reply(local_models()))
        .command("model_folders", |_args, _app| host::reply(model_folders()))
        .command("add_model_folder", |args, _app| host::reply(add_model_folder(host::arg::<String>(&args, "path")?)))
        .command("remove_model_folder", |args, _app| {
            host::reply(remove_model_folder(host::arg::<String>(&args, "path")?))
        })
        .command("set_model_autodetect", |args, _app| {
            host::reply(set_model_autodetect(host::arg::<bool>(&args, "on")?))
        })
        .command("arena_ask", |args, _app| {
            host::reply(host::block_on(arena_ask(
                host::arg::<String>(&args, "model")?,
                host::arg::<String>(&args, "prompt")?,
                host::arg::<Option<String>>(&args, "system")?,
            )))
        })
        .command("model_export", |args, _app| {
            host::reply(model_export(
                host::arg::<String>(&args, "model")?,
                host::arg::<String>(&args, "output")?,
                host::arg::<String>(&args, "format")?,
            ))
        })
        .command("synth_preview", |args, _app| {
            host::reply(host::block_on(synth_preview(
                host::arg::<cascade_cli::recipes::Recipe>(&args, "recipe")?,
                host::arg::<Option<usize>>(&args, "rows")?,
            )))
        })
        .command("synth_stop", |_args, _app| {
            synth_stop();
            Ok(serde_json::Value::Null)
        })
        .command("launch_intent", |_args, _app| host::json(launch_intent()))
}
