//! The 3D generation screen's commands: text and image to 3D, operations on generated models, export, and the engines
//! and keys they use.

use cascade_cli::meshes::{self, Mesh, Operation, Provider, Request, Status};
use cascade_cli::shapegen;
use serde::Serialize;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};
use tauri_plugin_dialog::DialogExt;

static ACTIVE: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn workspace() -> Result<PathBuf, String> {
    crate::turns::workspace().map_err(|e| format!("{e:#}"))
}

fn text(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[derive(Clone, Serialize)]
struct Update {
    session: String,
    mesh: Mesh,
}

fn claim(id: &str) -> bool {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert(id.to_string())
}

/// The tray asks this before quitting; phones have no tray.
#[cfg_attr(mobile, allow(dead_code))]
pub fn busy() -> bool {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|set| !set.is_empty())
}

fn release(id: &str) {
    if let Some(active) = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        active.remove(id);
    }
}

fn launch(app: AppHandle, workspace: PathBuf, session: String, id: String, image: Option<PathBuf>) {
    if !claim(&id) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let emitter = app.clone();
        let target = session.clone();
        let notify = move |mesh: &Mesh| {
            let _ = emitter.emit("cascade://mesh", Update { session: target.clone(), mesh: mesh.clone() });
        };
        meshes::run(&workspace, &session, &id, image, &notify).await;
        release(&id);
    });
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_list(app: AppHandle, session_id: String) -> Result<Vec<Mesh>, String> {
    let workspace = workspace()?;
    let list = meshes::list(&workspace, &session_id).map_err(text)?;
    for mesh in list.iter().filter(|m| m.status == Status::Running) {
        launch(app.clone(), workspace.clone(), session_id.clone(), mesh.id.clone(), None);
    }
    Ok(list)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_generate(app: AppHandle, session_id: String, request: Request) -> Result<Mesh, String> {
    let workspace = workspace()?;
    let mesh = meshes::start(&workspace, &session_id, &request).map_err(text)?;
    launch(app, workspace, session_id, mesh.id.clone(), request.image);
    Ok(mesh)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_operate(app: AppHandle, session_id: String, operation: Operation) -> Result<Mesh, String> {
    let workspace = workspace()?;
    let mesh = meshes::start_op(&workspace, &session_id, &operation).map_err(text)?;
    launch(app, workspace, session_id, mesh.id.clone(), None);
    Ok(mesh)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_model(session_id: String, id: String) -> Result<tauri::ipc::Response, String> {
    Ok(tauri::ipc::Response::new(meshes::model(&workspace()?, &session_id, &id).map_err(text)?))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_remove(session_id: String, id: String) -> Result<Vec<Mesh>, String> {
    meshes::remove(&workspace()?, &session_id, &id).map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn mesh_export(app: AppHandle, session_id: String, id: String, name: String) -> Result<bool, String> {
    let workspace = workspace()?;
    let bytes = meshes::model(&workspace, &session_id, &id).map_err(text)?;
    let file: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .take(60)
        .collect::<String>()
        .trim()
        .to_string();
    let picker = app
        .dialog()
        .file()
        .set_title("Save 3D model")
        .set_file_name(format!("{}.glb", if file.is_empty() { "model" } else { &file }))
        .add_filter("glTF binary", &["glb"]);
    let Some(chosen) =
        tauri::async_runtime::spawn_blocking(move || picker.blocking_save_file()).await.map_err(|e| e.to_string())?
    else {
        return Ok(false);
    };
    let path = chosen.into_path().map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())?;
    Ok(true)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn mesh_from_photos(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let picker = app.dialog().file().set_title("Choose the folder of photos");
        let Some(chosen) = crate::pick_folder(picker) else { return Ok(None) };
        let folder = chosen.into_path().map_err(|e| e.to_string())?;
        let out = (1..)
            .map(|n| folder.join(if n == 1 { "model.glb".to_string() } else { format!("model-{n}.glb") }))
            .find(|path| !path.exists() && !path.with_extension("ply").exists())
            .ok_or_else(|| "no free file name".to_string())?;
        let options = cascade_cli::photogrammetry::Options {
            out,
            detail: 160,
            focal: 1.2,
            route: "auto".into(),
            quality: "medium".into(),
        };
        let report = cascade_cli::photogrammetry::photos_to_model(&[folder], &options).map_err(|e| format!("{e:#}"))?;
        Ok(Some(report.glb.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command(rename_all = "snake_case")]
pub async fn mesh_pick_image(app: AppHandle) -> Result<Option<String>, String> {
    let picker = app
        .dialog()
        .file()
        .set_title("Choose an image for the 3D model")
        .add_filter("Image", &["png", "jpg", "jpeg", "webp"]);
    let Some(chosen) =
        tauri::async_runtime::spawn_blocking(move || picker.blocking_pick_file()).await.map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    Ok(Some(chosen.into_path().map_err(|e| e.to_string())?.to_string_lossy().into_owned()))
}

#[derive(Serialize)]
pub struct Keys {
    meshy: bool,
    tripo: bool,
    fal: bool,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_keys() -> Result<Keys, String> {
    let workspace = workspace()?;
    let has = |p: Provider| cascade_cli::api::has_key(&workspace, p.key_id());
    Ok(Keys { meshy: has(Provider::Meshy), tripo: has(Provider::Tripo), fal: has(Provider::Fal) })
}

#[derive(Serialize)]
pub struct Engines {
    variants: &'static [shapegen::Variant],
    installed: Vec<shapegen::Installed>,
    downloading: Vec<String>,
    fal: Vec<(&'static str, &'static str)>,
}

static FETCHES: Mutex<Vec<(String, Arc<AtomicBool>)>> = Mutex::new(Vec::new());

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_engines() -> Result<Engines, String> {
    let workspace = workspace()?;
    let downloading = FETCHES.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(id, _)| id.clone()).collect();
    Ok(Engines {
        variants: shapegen::VARIANTS,
        installed: shapegen::installed(&workspace),
        downloading,
        fal: meshes::FAL_MODELS.iter().map(|m| (m.0, m.1)).collect(),
    })
}

#[derive(Clone, Serialize)]
struct Fetch {
    id: String,
    kind: &'static str,
    written: u64,
    total: Option<u64>,
    error: Option<String>,
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_engine_download(app: AppHandle, id: String) -> Result<(), String> {
    let workspace = workspace()?;
    let dir = shapegen::folder(&workspace, &id).map_err(text)?;
    let variant = shapegen::variant(&id).map_err(text)?;
    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut fetches = FETCHES.lock().unwrap_or_else(|e| e.into_inner());
        if fetches.iter().any(|(i, _)| i == &id) {
            return Err(format!("{} is already downloading", variant.name));
        }
        fetches.push((id.clone(), flag.clone()));
    }
    tauri::async_runtime::spawn(async move {
        let emit = |kind: &'static str, written: u64, total: Option<u64>, error: Option<String>| {
            let _ = app.emit("cascade://mesh-engine", Fetch { id: id.clone(), kind, written, total, error });
        };
        let mut result = Ok(());
        for (remote, local) in shapegen::files(&id).unwrap_or_default() {
            let progress_app = app.clone();
            let progress_id = id.clone();
            let big = local != "config.yaml";
            let watch = cascade_cli::model::Watch {
                progress: big.then(|| -> cascade_cli::model::Progress {
                    Arc::new(move |written, total| {
                        let _ = progress_app.emit(
                            "cascade://mesh-engine",
                            Fetch { id: progress_id.clone(), kind: "progress", written, total, error: None },
                        );
                    })
                }),
                cancel: Some(flag.clone()),
            };
            let outcome = async {
                let url = cascade_cli::model::hub::download_url(variant.repo, &remote)?;
                cascade_cli::model::fetch(&workspace, &url, &dir.join(local), &watch).await
            }
            .await;
            if let Err(error) = outcome {
                result = Err(error);
                break;
            }
        }
        FETCHES.lock().unwrap_or_else(|e| e.into_inner()).retain(|(i, _)| i != &id);
        match result {
            Ok(()) => emit("done", 0, None, None),
            Err(error) => emit("error", 0, None, Some(format!("{error:#}"))),
        }
    });
    Ok(())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_engine_cancel(id: String) -> bool {
    FETCHES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter(|(i, _)| i == &id)
        .map(|(_, flag)| flag.store(true, Ordering::Relaxed))
        .count()
        > 0
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_engine_remove(id: String) -> Result<Engines, String> {
    shapegen::remove(&workspace()?, &id).map_err(text)?;
    mesh_engines()
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_stop(id: String) -> bool {
    meshes::stop(&id)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_set_key(provider: Provider, key: String) -> Result<Keys, String> {
    if matches!(provider, Provider::Cascade | Provider::Local) {
        return Err("models made on this computer need no key".into());
    }
    let workspace = workspace()?;
    if key.trim().is_empty() {
        cascade_cli::api::remove_key(&workspace, provider.key_id()).map_err(text)?;
    } else {
        cascade_cli::api::set_key(&workspace, provider.key_id(), key.trim()).map_err(text)?;
    }
    mesh_keys()
}

#[derive(serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Studio {
    Refine {
        #[serde(flatten)]
        settings: cascade_cli::studio::Refine,
    },
    AutoRig {
        kind: String,
    },
    Preset {
        name: String,
    },
    Edit {
        #[serde(flatten)]
        edit: cascade_cli::rigging::Edit,
    },
}

#[tauri::command(rename_all = "snake_case")]
pub async fn mesh_studio(session_id: String, id: String, studio: Studio) -> Result<Mesh, String> {
    let workspace = workspace()?;
    let ticket = format!("studio-{id}");
    if !claim(&ticket) {
        return Err("this model is already being worked on".into());
    }
    let result = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Mesh> {
        let mesh = meshes::find(&workspace, &session_id, &id)?;
        let bytes = meshes::model(&workspace, &session_id, &mesh.id)?;
        match studio {
            Studio::Refine { settings } => {
                let (glb, report) = cascade_cli::studio::refine(&bytes, &settings)?;
                meshes::add_cascade(
                    &workspace,
                    &session_id,
                    &format!("{} \u{b7} refined", mesh.title),
                    &report.describe(),
                    &glb,
                    None,
                    Some(mesh.id.clone()),
                )
            }
            Studio::AutoRig { kind } => {
                let (glb, count, info) = cascade_cli::rigging::autorig(&bytes, &kind)?;
                meshes::add_cascade(
                    &workspace,
                    &session_id,
                    &format!("{} \u{b7} rigged", mesh.title),
                    &format!("{} rig, {count} bones", info.kind),
                    &glb,
                    Some(meshes::Op::Rig { height: info.height }),
                    Some(mesh.id.clone()),
                )
            }
            Studio::Edit { edit } => {
                let glb = cascade_cli::rigging::edit(&bytes, &edit)?;
                if mesh.provider == Provider::Cascade {
                    meshes::replace_model(&workspace, &session_id, &mesh.id, &glb)
                } else {
                    meshes::add_cascade(
                        &workspace,
                        &session_id,
                        &format!("{} \u{b7} edited", mesh.title),
                        &mesh.prompt,
                        &glb,
                        mesh.op.clone(),
                        Some(mesh.id.clone()),
                    )
                }
            }
            Studio::Preset { name } => {
                let clip = cascade_cli::rigging::preset(&bytes, &name)?;
                let (glb, _) = cascade_cli::rigging::animate(&bytes, &clip)?;
                if mesh.provider == Provider::Cascade {
                    meshes::replace_model(&workspace, &session_id, &mesh.id, &glb)
                } else {
                    meshes::add_cascade(
                        &workspace,
                        &session_id,
                        &format!("{} \u{b7} {name}", mesh.title),
                        &mesh.prompt,
                        &glb,
                        mesh.op.clone(),
                        Some(mesh.id.clone()),
                    )
                }
            }
        }
    })
    .await;
    release(&ticket);
    result.map_err(|e| e.to_string())?.map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn mesh_repaint(session_id: String, id: String, prompt: String) -> Result<Mesh, String> {
    let workspace = workspace()?;
    let provider = cascade_cli::api::image_provider(&workspace)
        .ok_or("add an OpenAI provider under Models & API to paint models")?;
    let mesh = meshes::find(&workspace, &session_id, &id).map_err(text)?;
    let bytes = meshes::model(&workspace, &session_id, &mesh.id).map_err(text)?;
    let source = bytes.clone();
    let views = tauri::async_runtime::spawn_blocking(move || cascade_cli::studio::texture_views(&source))
        .await
        .map_err(|e| e.to_string())?
        .map_err(text)?;
    let painted = cascade_cli::api::edit_image(
        &workspace,
        Some(&provider),
        views,
        None,
        &cascade_cli::studio::texture_prompt(&prompt),
    )
    .await
    .map_err(text)?;
    let glb = tauri::async_runtime::spawn_blocking(move || cascade_cli::studio::texture_project(&bytes, &painted))
        .await
        .map_err(|e| e.to_string())?
        .map_err(text)?;
    meshes::add_cascade(
        &workspace,
        &session_id,
        &format!("{} \u{b7} textured", mesh.title),
        &prompt,
        &glb,
        mesh.op.clone(),
        Some(mesh.id.clone()),
    )
    .map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_materials(session_id: String, id: String) -> Result<Vec<cascade_cli::rigging::MaterialInfo>, String> {
    let workspace = workspace()?;
    let bytes = meshes::model(&workspace, &session_id, &id).map_err(text)?;
    cascade_cli::rigging::materials(&bytes).map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn mesh_rename(session_id: String, id: String, title: String) -> Result<Mesh, String> {
    meshes::rename(&workspace()?, &session_id, &id, &title).map_err(text)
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
        .command("mesh_remove", |args, _app| {
            host::reply(mesh_remove(host::arg::<String>(&args, "session_id")?, host::arg::<String>(&args, "id")?))
        })
        .command("mesh_keys", |_args, _app| host::reply(mesh_keys()))
        .command("mesh_engines", |_args, _app| host::reply(mesh_engines()))
        .command("mesh_engine_cancel", |args, _app| host::json(mesh_engine_cancel(host::arg::<String>(&args, "id")?)))
        .command("mesh_engine_remove", |args, _app| host::reply(mesh_engine_remove(host::arg::<String>(&args, "id")?)))
        .command("mesh_stop", |args, _app| host::json(mesh_stop(host::arg::<String>(&args, "id")?)))
        .command("mesh_set_key", |args, _app| {
            host::reply(mesh_set_key(host::arg::<Provider>(&args, "provider")?, host::arg::<String>(&args, "key")?))
        })
        .command("mesh_studio", |args, _app| {
            host::reply(host::block_on(mesh_studio(
                host::arg::<String>(&args, "session_id")?,
                host::arg::<String>(&args, "id")?,
                host::arg::<Studio>(&args, "studio")?,
            )))
        })
        .command("mesh_repaint", |args, _app| {
            host::reply(host::block_on(mesh_repaint(
                host::arg::<String>(&args, "session_id")?,
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "prompt")?,
            )))
        })
        .command("mesh_materials", |args, _app| {
            host::reply(mesh_materials(host::arg::<String>(&args, "session_id")?, host::arg::<String>(&args, "id")?))
        })
        .command("mesh_rename", |args, _app| {
            host::reply(mesh_rename(
                host::arg::<String>(&args, "session_id")?,
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "title")?,
            ))
        })
}
