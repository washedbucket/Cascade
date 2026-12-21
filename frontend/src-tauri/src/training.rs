//! Training commands: adapters, new models, Cascade Mini, distillation from a teacher model, estimates, merging and
//! applying adapters, each cancellable and reporting progress.

use cascade_cli::train::{self, Blueprint, CreateJob, LoraJob, Progress};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

static JOBS: Mutex<Option<HashMap<String, Arc<AtomicBool>>>> = Mutex::new(None);

#[derive(Serialize, Clone)]
struct Update {
    id: String,
    progress: Option<Progress>,
    done: Option<PathBuf>,
    error: Option<String>,
}

fn job_id() -> Result<String, String> {
    let mut bytes = [0u8; 8];
    extras::random::fill(&mut bytes).map_err(|e| format!("no secure randomness: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn launch(
    app: AppHandle,
    work: impl FnOnce(&AtomicBool, &mut dyn FnMut(Progress)) -> anyhow::Result<PathBuf> + Send + 'static,
) -> Result<String, String> {
    let id = job_id()?;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
        let jobs = jobs.get_or_insert_with(HashMap::new);
        if jobs.len() >= 2 {
            return Err("two training jobs are already running; stop one first".into());
        }
        jobs.insert(id.clone(), cancel.clone());
    }
    let job = id.clone();
    std::thread::Builder::new()
        .name("cascade-train".into())
        .spawn(move || {
            let emitter = app.clone();
            let tag = job.clone();
            let mut report = move |progress: Progress| {
                let _ = emitter.emit(
                    "cascade://train",
                    Update { id: tag.clone(), progress: Some(progress), done: None, error: None },
                );
            };
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&cancel, &mut report)));
            let update = match outcome {
                Ok(Ok(path)) => Update { id: job.clone(), progress: None, done: Some(path), error: None },
                Ok(Err(error)) => {
                    Update { id: job.clone(), progress: None, done: None, error: Some(format!("{error:#}")) }
                }
                Err(_) => Update {
                    id: job.clone(),
                    progress: None,
                    done: None,
                    error: Some("training stopped after an internal error".into()),
                },
            };
            let _ = app.emit("cascade://train", update);
            if let Some(jobs) = JOBS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                jobs.remove(&job);
            }
        })
        .map_err(|e| format!("could not start training: {e}"))?;
    Ok(id)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn train_lora(app: AppHandle, mut job: LoraJob) -> Result<String, String> {
    let workspace = crate::turns::workspace().map_err(|e| format!("{e:#}"))?;
    if job.output.as_os_str().is_empty() {
        let name = job.model.file_stem().and_then(|s| s.to_str()).unwrap_or("adapter").to_string();
        job.output = train::default_output(&workspace, &name, true);
    }
    launch(app, move |cancel, report| train::lora(&job, cancel, report))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn train_create(app: AppHandle, mut job: CreateJob) -> Result<String, String> {
    let workspace = crate::turns::workspace().map_err(|e| format!("{e:#}"))?;
    if job.output.as_os_str().is_empty() {
        job.output = train::default_output(&workspace, &job.blueprint.name, false);
    }
    launch(app, move |cancel, report| train::create(&job, cancel, report))
}

/// Returns the model type, the blueprint and an estimated weight count for a hub model's architecture. The Train
/// page's New model tab shows it and passes the blueprint to `train_create`. `train_bases` lists only the other bases.
#[tauri::command(rename_all = "snake_case")]
pub async fn train_arch(
    repo: String,
    width: usize,
    layers: usize,
    context: usize,
) -> Result<serde_json::Value, String> {
    let workspace = crate::turns::workspace().map_err(|e| format!("{e:#}"))?;
    let config = cascade_cli::model::hub::config(&workspace, &repo).await.map_err(|e| format!("{e:#}"))?;
    let blueprint = train::Blueprint::from_config(&config, width, layers, context).map_err(|e| format!("{e:#}"))?;
    let weights = train::estimate(&blueprint, 4096);
    Ok(serde_json::json!({ "kind": config.get("model_type"), "blueprint": blueprint, "weights": weights }))
}

/// The language model shapes (dense, moe, mla, mla-moe, hybrid, mtp) and the other bases, with what each is for.
#[tauri::command(async, rename_all = "snake_case")]
pub fn train_bases() -> serde_json::Value {
    serde_json::json!({
        "bases": train::bases::KINDS.iter().map(|(kind, name, about)| serde_json::json!({ "name": name, "about": about, "spec": train::bases::Spec::for_kind(*kind) })).collect::<Vec<_>>(),
    })
}

/// Trains a classifier, vision, audio, omni, picture, video or shape model.
#[tauri::command(async, rename_all = "snake_case")]
pub fn train_base(app: AppHandle, mut job: train::bases::Job) -> Result<String, String> {
    let workspace = crate::turns::workspace().map_err(|e| format!("{e:#}"))?;
    if job.output.as_os_str().is_empty() {
        job.output = train::default_output(&workspace, &job.spec.name, false);
    }
    launch(app, move |cancel, report| train::bases::train(&job, cancel, report))
}

/// Runs a model trained from a base.
#[tauri::command(async, rename_all = "snake_case")]
pub fn train_base_run(
    model: std::path::PathBuf,
    request: train::bases::Request,
) -> Result<train::bases::Answer, String> {
    train::bases::run(&model, &request).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn train_agent(app: AppHandle, mut job: train::agent::AgentJob) -> Result<String, String> {
    let workspace = crate::turns::workspace().map_err(|e| format!("{e:#}"))?;
    if job.output.as_os_str().is_empty() {
        job.output = train::default_output(&workspace, "cascade-mini", false);
    }
    launch(app, move |cancel, report| train::agent::train(&job, cancel, report))
}

/// Distillation: a teacher (API or local model) teaches a local student.
#[tauri::command(async, rename_all = "snake_case")]
pub fn train_distill(app: AppHandle, mut job: train::distill::DistillJob) -> Result<String, String> {
    let workspace = crate::turns::workspace().map_err(|e| format!("{e:#}"))?;
    if job.output.as_os_str().is_empty() {
        let name = format!("{}-distilled", job.student.file_stem().and_then(|s| s.to_str()).unwrap_or("student"));
        job.output = train::default_output(&workspace, &name, job.method != "full");
    }
    launch(app, move |cancel, report| train::distill::distill(&workspace, &job, cancel, report))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn train_cancel(id: String) -> Result<(), String> {
    let jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
    let flag = jobs.as_ref().and_then(|j| j.get(&id)).ok_or("no running training job with that id")?;
    flag.store(true, Ordering::Relaxed);
    Ok(())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn train_estimate(blueprint: Blueprint, vocab: usize) -> usize {
    train::estimate(&blueprint, vocab)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn train_merge(base: PathBuf, adapter: PathBuf, output: PathBuf, strength: Option<f32>) -> Result<PathBuf, String> {
    train::merge(&base, &adapter, &output, strength.unwrap_or(1.0)).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn train_apply(reference: String, adapter: PathBuf, strength: Option<f32>) -> Result<String, String> {
    let workspace = crate::turns::workspace().map_err(|e| format!("{e:#}"))?;
    train::apply(&workspace, &reference, &adapter, strength.unwrap_or(1.0)).map_err(|e| format!("{e:#}"))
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
        .command("train_arch", |args, _app| {
            host::reply(host::block_on(train_arch(
                host::arg::<String>(&args, "repo")?,
                host::arg::<usize>(&args, "width")?,
                host::arg::<usize>(&args, "layers")?,
                host::arg::<usize>(&args, "context")?,
            )))
        })
        .command("train_bases", |_args, _app| host::json(train_bases()))
        .command("train_cancel", |args, _app| host::reply(train_cancel(host::arg::<String>(&args, "id")?)))
        .command("train_estimate", |args, _app| {
            host::json(train_estimate(host::arg::<Blueprint>(&args, "blueprint")?, host::arg::<usize>(&args, "vocab")?))
        })
        .command("train_merge", |args, _app| {
            host::reply(train_merge(
                host::arg::<PathBuf>(&args, "base")?,
                host::arg::<PathBuf>(&args, "adapter")?,
                host::arg::<PathBuf>(&args, "output")?,
                host::arg::<Option<f32>>(&args, "strength")?,
            ))
        })
        .command("train_apply", |args, _app| {
            host::reply(train_apply(
                host::arg::<String>(&args, "reference")?,
                host::arg::<PathBuf>(&args, "adapter")?,
                host::arg::<Option<f32>>(&args, "strength")?,
            ))
        })
}
