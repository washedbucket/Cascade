//! 3D generation: text and pictures to 3D models through providers or on this computer, the operations on them, checks
//! on every GLB file, and export.

use crate::network::{self, Destination};
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Utc};
use netwrd::compat::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const PURPOSE: &str = "mesh";
const INDEX_BYTES: u64 = 1 << 20;
pub const MAX_MODEL_BYTES: usize = 150 << 20;
const MAX_IMAGE_BYTES: usize = 20 << 20;
const MAX_MESHES: usize = 200;
const MAX_PROMPT: usize = 800;
const POLL: Duration = Duration::from_secs(5);
const DEADLINE: Duration = Duration::from_secs(30 * 60);
const MESHY: &str = "https://api.meshy.ai";
const TRIPO: &str = "https://openapi.tripo3d.ai/v3";
const FAL: &str = "https://queue.fal.run/";

pub const FAL_MODELS: &[(&str, &str, &str)] = &[
    ("fal-ai/hunyuan3d/v2", "Hunyuan3D 2", "input_image_url"),
    ("fal-ai/hunyuan3d/v2/mini", "Hunyuan3D 2 mini", "input_image_url"),
    ("fal-ai/hunyuan3d/v2/turbo", "Hunyuan3D 2 turbo", "input_image_url"),
    ("fal-ai/trellis", "TRELLIS", "image_url"),
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Meshy,
    Tripo,
    Cascade,
    Local,
    Fal,
}

impl Provider {
    pub fn key_id(self) -> &'static str {
        match self {
            Self::Meshy => "mesh-meshy",
            Self::Tripo => "mesh-tripo",
            Self::Fal => "mesh-fal",
            Self::Cascade | Self::Local => "",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Meshy => "Meshy",
            Self::Tripo => "Tripo",
            Self::Cascade => "Cascade",
            Self::Local => "Cascade engine",
            Self::Fal => "fal",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Running,
    Ready,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Op {
    Texture { prompt: String },
    Rig { height: f32 },
    Animate { action: String },
}

const MESHY_ACTIONS: &[(&str, u32)] =
    &[("idle", 0), ("walk", 1), ("run", 14), ("jump", 466), ("dance", 22), ("wave", 28)];
const TRIPO_ACTIONS: &[&str] =
    &["idle", "walk", "run", "jump", "climb", "dive", "slash", "shoot", "hurt", "fall", "turn"];

impl Op {
    fn label(&self) -> String {
        match self {
            Self::Texture { .. } => "textured".into(),
            Self::Rig { .. } => "rigged".into(),
            Self::Animate { action } => action.clone(),
        }
    }

    fn stage(&self) -> &'static str {
        match self {
            Self::Texture { .. } => "texturing",
            Self::Rig { .. } => "rigging",
            Self::Animate { .. } => "animating",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Operation {
    pub source: String,
    pub provider: Provider,
    pub op: Op,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mesh {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub provider: Provider,
    pub from_image: bool,
    pub textured: bool,
    pub status: Status,
    #[serde(default)]
    pub stage: String,
    #[serde(default)]
    pub progress: u8,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub remote: Vec<String>,
    #[serde(default)]
    pub bytes: usize,
    pub created: DateTime<Utc>,
    #[serde(default)]
    pub op: Option<Op>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub settings: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Request {
    pub prompt: String,
    #[serde(default)]
    pub title: Option<String>,
    pub provider: Provider,
    #[serde(default = "yes")]
    pub textured: bool,
    #[serde(default)]
    pub image: Option<PathBuf>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub settings: Option<crate::shapegen::Options>,
}

fn yes() -> bool {
    true
}

static LOCK: Mutex<()> = Mutex::new(());

fn dir(workspace: &Path, session: &str) -> PathBuf {
    workspace.join(".cascade").join("meshes").join(session)
}

fn model_path(workspace: &Path, session: &str, id: &str) -> PathBuf {
    dir(workspace, session).join(format!("{id}.glb"))
}

fn valid_mesh_id(id: &str) -> Result<()> {
    ensure!(id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()), "invalid model id");
    Ok(())
}

pub fn list(workspace: &Path, session: &str) -> Result<Vec<Mesh>> {
    crate::session::validate_id(session)?;
    let file = dir(workspace, session).join("index");
    if !file.exists() {
        return Ok(Vec::new());
    }
    let key = crate::vault::master_key(workspace)?;
    let bytes = crate::vault::open(&key, PURPOSE, session, &crate::vault::read_bounded(&file, INDEX_BYTES)?)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn save_list(workspace: &Path, session: &str, meshes: &[Mesh]) -> Result<()> {
    let folder = dir(workspace, session);
    std::fs::create_dir_all(&folder)?;
    let key = crate::vault::master_key(workspace)?;
    crate::config::write_atomic(
        &folder.join("index"),
        &crate::vault::seal(&key, PURPOSE, session, &serde_json::to_vec(meshes)?)?,
    )
}

fn change(workspace: &Path, session: &str, id: &str, apply: impl FnOnce(&mut Mesh)) -> Result<Mesh> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut meshes = list(workspace, session)?;
    let mesh = meshes.iter_mut().find(|m| m.id == id).context("that model is no longer in this chat")?;
    apply(mesh);
    let updated = mesh.clone();
    save_list(workspace, session, &meshes)?;
    Ok(updated)
}

pub fn model(workspace: &Path, session: &str, id: &str) -> Result<Vec<u8>> {
    crate::session::validate_id(session)?;
    valid_mesh_id(id)?;
    let key = crate::vault::master_key(workspace)?;
    let sealed = crate::vault::read_bounded(&model_path(workspace, session, id), MAX_MODEL_BYTES as u64 + 4096)?;
    Ok(crate::vault::open(&key, PURPOSE, &format!("{session}/{id}"), &sealed)?.to_vec())
}

fn store_model(workspace: &Path, session: &str, id: &str, bytes: &[u8]) -> Result<()> {
    check_glb(bytes)?;
    let key = crate::vault::master_key(workspace)?;
    std::fs::create_dir_all(dir(workspace, session))?;
    crate::config::write_atomic(
        &model_path(workspace, session, id),
        &crate::vault::seal(&key, PURPOSE, &format!("{session}/{id}"), bytes)?,
    )
}

pub fn check_glb(bytes: &[u8]) -> Result<()> {
    ensure!(bytes.len() >= 20 && bytes.len() <= MAX_MODEL_BYTES, "the model file has an unexpected size");
    ensure!(&bytes[0..4] == b"glTF", "the model is not a GLB file");
    ensure!(u32::from_le_bytes(bytes[4..8].try_into()?) == 2, "only glTF 2.0 models are supported");
    let declared = u32::from_le_bytes(bytes[8..12].try_into()?) as usize;
    ensure!(declared <= bytes.len(), "the model file is truncated");
    let json_len = u32::from_le_bytes(bytes[12..16].try_into()?) as usize;
    ensure!(&bytes[16..20] == b"JSON" && 20 + json_len <= declared, "the model has no readable scene description");
    serde_json::from_slice::<Value>(&bytes[20..20 + json_len])
        .context("the model's scene description is not valid JSON")?;
    Ok(())
}

pub fn remove(workspace: &Path, session: &str, id: &str) -> Result<Vec<Mesh>> {
    valid_mesh_id(id)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut meshes = list(workspace, session)?;
    meshes.retain(|m| m.id != id);
    save_list(workspace, session, &meshes)?;
    let _ = std::fs::remove_file(model_path(workspace, session, id));
    Ok(meshes)
}

pub fn delete(workspace: &Path, session: &str) -> Result<()> {
    crate::session::validate_id(session)?;
    let folder = dir(workspace, session);
    if folder.exists() {
        std::fs::remove_dir_all(folder)?;
    }
    Ok(())
}

pub fn copy(workspace: &Path, from: &str, to: &str) -> Result<()> {
    let meshes = list(workspace, from)?;
    if meshes.is_empty() {
        return Ok(());
    }
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let kept: Vec<Mesh> = meshes.into_iter().filter(|m| m.status != Status::Running).collect();
    for mesh in kept.iter().filter(|m| m.status == Status::Ready) {
        store_model(workspace, to, &mesh.id, &model(workspace, from, &mesh.id)?)?;
    }
    save_list(workspace, to, &kept)
}

pub fn start(workspace: &Path, session: &str, request: &Request) -> Result<Mesh> {
    crate::session::validate_id(session)?;
    let prompt: String =
        request.prompt.chars().filter(|c| !c.is_control()).take(MAX_PROMPT).collect::<String>().trim().to_string();
    ensure!(
        request.provider != Provider::Cascade,
        "models built by Cascade come from the chat model's mesh_build tool"
    );
    ensure!(!prompt.is_empty() || request.image.is_some(), "describe the model or pick an image");
    let mut model = None;
    match request.provider {
        Provider::Local => {
            let id = request.model.as_deref().context("choose which 3D model runs on this computer")?;
            let variant = crate::shapegen::variant(id)?;
            ensure!(
                crate::shapegen::installed(workspace).iter().any(|m| m.id == id && m.ready),
                "download {} first under 3D models",
                variant.name
            );
            ensure!(
                request.image.is_some(),
                "{} makes shapes from a picture; pick one, or make one first with the image model",
                variant.name
            );
            model = Some(id.to_string());
        }
        Provider::Fal => {
            let id = request.model.as_deref().unwrap_or(FAL_MODELS[0].0);
            ensure!(FAL_MODELS.iter().any(|m| m.0 == id), "{id} is not a fal model Cascade knows");
            ensure!(request.image.is_some(), "fal models make shapes from a picture; pick one first");
            model = Some(id.to_string());
        }
        _ => {}
    }
    ensure!(
        request.provider == Provider::Local || crate::api::has_key(workspace, request.provider.key_id()),
        "add your {} API key first",
        request.provider.label()
    );
    let settings = match &request.settings {
        Some(options) if request.provider == Provider::Local => Some(serde_json::to_value(options)?),
        _ => None,
    };
    let title = request.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| {
        if prompt.is_empty() { "Model from image".into() } else { prompt.chars().take(60).collect() }
    });
    let id: String = crate::vault::random_bytes::<8>()?.iter().map(|b| format!("{b:02x}")).collect();
    let textured = request.textured && request.provider != Provider::Local;
    let mesh = Mesh {
        id,
        title,
        prompt,
        provider: request.provider,
        from_image: request.image.is_some(),
        textured,
        status: Status::Running,
        stage: "starting".into(),
        progress: 0,
        error: None,
        remote: Vec::new(),
        bytes: 0,
        created: Utc::now(),
        op: None,
        source: None,
        model,
        settings,
    };
    queue(workspace, session, mesh)
}

pub fn start_op(workspace: &Path, session: &str, operation: &Operation) -> Result<Mesh> {
    crate::session::validate_id(session)?;
    valid_mesh_id(&operation.source)?;
    let provider = operation.provider;
    ensure!(
        matches!(provider, Provider::Meshy | Provider::Tripo),
        "texturing, rigging and animation run on Meshy or Tripo"
    );
    ensure!(crate::api::has_key(workspace, provider.key_id()), "add your {} API key first", provider.label());
    let source = list(workspace, session)?
        .into_iter()
        .find(|m| m.id == operation.source)
        .context("that model is no longer in this chat")?;
    ensure!(source.status == Status::Ready, "wait until the model is ready");
    let op = match &operation.op {
        Op::Texture { prompt } => {
            let prompt: String =
                prompt.chars().filter(|c| !c.is_control()).take(600).collect::<String>().trim().to_string();
            ensure!(!prompt.is_empty(), "describe the look of the new texture");
            Op::Texture { prompt }
        }
        Op::Rig { height } => {
            ensure!(
                height.is_finite() && (0.1..=10.0).contains(height),
                "the character height must be between 0.1 and 10 meters"
            );
            Op::Rig { height: *height }
        }
        Op::Animate { action } => {
            ensure!(
                matches!(source.op, Some(Op::Rig { .. })) && source.provider == provider && !source.remote.is_empty(),
                "animate a model that {} rigged",
                provider.label()
            );
            let known = match provider {
                Provider::Meshy => MESHY_ACTIONS.iter().any(|(name, _)| name == action),
                _ => TRIPO_ACTIONS.contains(&action.as_str()),
            };
            ensure!(known, "{} has no {action} animation here", provider.label());
            Op::Animate { action: action.clone() }
        }
    };
    let id: String = crate::vault::random_bytes::<8>()?.iter().map(|b| format!("{b:02x}")).collect();
    let title: String = format!("{} \u{b7} {}", source.title, op.label()).chars().take(80).collect();
    let prompt = match &op {
        Op::Texture { prompt } => prompt.clone(),
        _ => String::new(),
    };
    let textured = source.textured || matches!(op, Op::Texture { .. });
    let mesh = Mesh {
        id,
        title,
        prompt,
        provider,
        from_image: false,
        textured,
        status: Status::Running,
        stage: "starting".into(),
        progress: 0,
        error: None,
        remote: Vec::new(),
        bytes: 0,
        created: Utc::now(),
        op: Some(op),
        source: Some(source.id),
        model: None,
        settings: None,
    };
    queue(workspace, session, mesh)
}

fn queue(workspace: &Path, session: &str, mesh: Mesh) -> Result<Mesh> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut meshes = list(workspace, session)?;
    ensure!(
        meshes.iter().filter(|m| m.status == Status::Running).count() < 4,
        "four models are already being made in this chat"
    );
    meshes.push(mesh.clone());
    if meshes.len() > MAX_MESHES {
        let extra = meshes.len() - MAX_MESHES;
        meshes.drain(..extra);
    }
    save_list(workspace, session, &meshes)?;
    Ok(mesh)
}

pub fn rename(workspace: &Path, session: &str, id: &str, title: &str) -> Result<Mesh> {
    crate::session::validate_id(session)?;
    valid_mesh_id(id)?;
    let title: String = title.chars().filter(|c| !c.is_control()).take(80).collect::<String>().trim().to_string();
    ensure!(!title.is_empty(), "give the model a name");
    change(workspace, session, id, |m| m.title = title)
}

pub fn find(workspace: &Path, session: &str, id: &str) -> Result<Mesh> {
    valid_mesh_id(id)?;
    let mesh = list(workspace, session)?
        .into_iter()
        .find(|m| m.id == id)
        .context("there is no model with that id in this chat; call mesh_inspect with {} to list them")?;
    ensure!(mesh.status == Status::Ready, "that model is not ready yet");
    Ok(mesh)
}

pub fn add_cascade(
    workspace: &Path,
    session: &str,
    title: &str,
    prompt: &str,
    glb: &[u8],
    op: Option<Op>,
    source: Option<String>,
) -> Result<Mesh> {
    crate::session::validate_id(session)?;
    check_glb(glb)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut meshes = list(workspace, session)?;
    let title: String = title.chars().filter(|c| !c.is_control()).take(80).collect::<String>().trim().to_string();
    let prompt: String = prompt.chars().filter(|c| !c.is_control()).take(MAX_PROMPT).collect();
    let id: String = crate::vault::random_bytes::<8>()?.iter().map(|b| format!("{b:02x}")).collect();
    store_model(workspace, session, &id, glb)?;
    let mesh = Mesh {
        id,
        title,
        prompt,
        provider: Provider::Cascade,
        from_image: false,
        textured: false,
        status: Status::Ready,
        stage: "ready".into(),
        progress: 100,
        error: None,
        remote: Vec::new(),
        bytes: glb.len(),
        created: Utc::now(),
        op,
        source,
        model: None,
        settings: None,
    };
    meshes.push(mesh.clone());
    if meshes.len() > MAX_MESHES {
        let extra = meshes.len() - MAX_MESHES;
        for gone in meshes.drain(..extra) {
            let _ = std::fs::remove_file(model_path(workspace, session, &gone.id));
        }
    }
    save_list(workspace, session, &meshes)?;
    Ok(mesh)
}

pub fn replace_model(workspace: &Path, session: &str, id: &str, glb: &[u8]) -> Result<Mesh> {
    valid_mesh_id(id)?;
    check_glb(glb)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut meshes = list(workspace, session)?;
    let mesh = meshes.iter_mut().find(|m| m.id == id).context("that model is no longer in this chat")?;
    ensure!(mesh.provider == Provider::Cascade, "only models made in Cascade are changed in place");
    store_model(workspace, session, id, glb)?;
    mesh.bytes = glb.len();
    mesh.created = Utc::now();
    let updated = mesh.clone();
    save_list(workspace, session, &meshes)?;
    Ok(updated)
}

pub fn store_built(
    workspace: &Path,
    session: &str,
    title: &str,
    prompt: &str,
    glb: &[u8],
    replace: Option<&str>,
) -> Result<(Mesh, bool)> {
    let Some(id) = replace else {
        return add_cascade(workspace, session, title, prompt, glb, None, None).map(|m| (m, false));
    };
    crate::session::validate_id(session)?;
    valid_mesh_id(id)?;
    check_glb(glb)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut meshes = list(workspace, session)?;
    let mesh = meshes
        .iter_mut()
        .find(|m| m.id == id)
        .context("there is no model with that id in this chat; build a new one without replace")?;
    ensure!(mesh.provider == Provider::Cascade, "only models built with mesh_build can be replaced");
    store_model(workspace, session, id, glb)?;
    mesh.title = title.chars().filter(|c| !c.is_control()).take(80).collect::<String>().trim().to_string();
    mesh.prompt = prompt.chars().filter(|c| !c.is_control()).take(MAX_PROMPT).collect();
    mesh.bytes = glb.len();
    mesh.status = Status::Ready;
    mesh.created = Utc::now();
    let updated = mesh.clone();
    save_list(workspace, session, &meshes)?;
    Ok((updated, true))
}

fn endpoint(base: &str, path: &str) -> Result<Url> {
    Ok(Url::parse(&format!("{base}{path}"))?)
}

fn checked(workspace: &Path, url: &Url) -> Result<()> {
    ensure!(url.scheme() == "https", "{} is not HTTPS", url.host_str().unwrap_or_default());
    network::check_url(&network::load(workspace)?, url, Destination::Public)
        .with_context(|| format!("the network policy does not allow {}", url.host_str().unwrap_or_default()))
}

fn bearer(workspace: &Path, provider: Provider) -> Result<extras::zeroize::Zeroizing<String>> {
    crate::api::key(workspace, provider.key_id())?
        .filter(|k| !k.trim().is_empty())
        .with_context(|| format!("add your {} API key first", provider.label()))
}

async fn send(workspace: &Path, provider: Provider, request: netwrd::compat::RequestBuilder) -> Result<Value> {
    let key = bearer(workspace, provider)?;
    let request = if provider == Provider::Fal {
        request.header(netwrd::compat::header::AUTHORIZATION, format!("Key {}", key.trim()))
    } else {
        request.bearer_auth(key.trim())
    };
    let response = request.timeout(Duration::from_secs(120)).send().await?;
    let bytes = network::read_limited(network::ensure_success(response).await?, 1 << 20).await?;
    let value: Value = serde_json::from_slice(&bytes).context("the 3D service sent an unreadable answer")?;
    if provider == Provider::Tripo && value["code"].as_i64().unwrap_or(0) != 0 {
        bail!("Tripo refused the request: {}", value["message"].as_str().unwrap_or("unknown error"));
    }
    Ok(value)
}

async fn post(workspace: &Path, provider: Provider, url: Url, body: Value) -> Result<Value> {
    checked(workspace, &url)?;
    send(workspace, provider, network::client(Destination::Public).post(url).json(&body)).await
}

async fn get(workspace: &Path, provider: Provider, url: Url) -> Result<Value> {
    checked(workspace, &url)?;
    send(workspace, provider, network::client(Destination::Public).get(url)).await
}

fn image_input(path: &Path) -> Result<(Vec<u8>, &'static str)> {
    let bytes = std::fs::read(path).with_context(|| format!("{} could not be read", path.display()))?;
    ensure!(bytes.len() <= MAX_IMAGE_BYTES, "the image is larger than 20 MB");
    let kind = if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        "jpeg"
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        bail!("use a PNG, JPEG or WebP image");
    };
    Ok((bytes, kind))
}

async fn start_remote(workspace: &Path, mesh: &Mesh, image: Option<&Path>, preview: Option<&str>) -> Result<String> {
    match mesh.provider {
        Provider::Meshy => {
            let value = if let Some(path) = image {
                let (bytes, kind) = image_input(path)?;
                ensure!(kind != "webp", "Meshy takes PNG or JPEG images");
                let data = format!("data:image/{kind};base64,{}", crate::api::base64(&bytes));
                let mut body = json!({"image_url": data, "should_texture": mesh.textured, "target_formats": ["glb"]});
                if !mesh.prompt.is_empty() && mesh.textured {
                    body["texture_prompt"] = mesh.prompt.clone().into();
                }
                post(workspace, mesh.provider, endpoint(MESHY, "/openapi/v1/image-to-3d")?, body).await?
            } else if let Some(preview) = preview {
                post(
                    workspace,
                    mesh.provider,
                    endpoint(MESHY, "/openapi/v2/text-to-3d")?,
                    json!({"mode": "refine", "preview_task_id": preview}),
                )
                .await?
            } else {
                post(
                    workspace,
                    mesh.provider,
                    endpoint(MESHY, "/openapi/v2/text-to-3d")?,
                    json!({"mode": "preview", "prompt": mesh.prompt, "target_formats": ["glb"]}),
                )
                .await?
            };
            value["result"].as_str().map(str::to_string).context("Meshy did not return a task id")
        }
        Provider::Tripo => {
            let value = if let Some(path) = image {
                let (bytes, kind) = image_input(path)?;
                let part = netwrd::compat::multipart::Part::bytes(bytes)
                    .file_name(format!("image.{kind}"))
                    .mime_str(&format!("image/{kind}"))?;
                let token = tripo_upload(workspace, part).await?;
                post(
                    workspace,
                    mesh.provider,
                    endpoint(TRIPO, "/generation/image-to-model")?,
                    json!({"file_token": token}),
                )
                .await?
            } else {
                post(
                    workspace,
                    mesh.provider,
                    endpoint(TRIPO, "/generation/text-to-model")?,
                    json!({"prompt": mesh.prompt}),
                )
                .await?
            };
            value["data"]["task_id"].as_str().map(str::to_string).context("Tripo did not return a task id")
        }
        Provider::Cascade | Provider::Local | Provider::Fal => bail!("this model is not made by Meshy or Tripo"),
    }
}

async fn tripo_upload(workspace: &Path, part: netwrd::compat::multipart::Part) -> Result<String> {
    let url = endpoint(TRIPO, "/files")?;
    checked(workspace, &url)?;
    let uploaded = send(
        workspace,
        Provider::Tripo,
        network::client(Destination::Public)
            .post(url)
            .multipart(netwrd::compat::multipart::Form::new().part("file", part)),
    )
    .await?;
    Ok(uploaded["data"]["file_token"]
        .as_str()
        .or(uploaded["data"]["image_token"].as_str())
        .context("Tripo did not accept the file")?
        .to_string())
}

async fn start_op_remote(workspace: &Path, session: &str, mesh: &Mesh, op: &Op) -> Result<String> {
    let source_id = mesh.source.as_deref().context("the model this came from is unknown")?;
    let source = list(workspace, session)?
        .into_iter()
        .find(|m| m.id == source_id)
        .context("the model this came from was removed from the chat")?;
    let task = (source.provider == mesh.provider).then(|| source.remote.last().cloned()).flatten();
    match mesh.provider {
        Provider::Meshy => {
            let mut body = match (&task, op) {
                (_, Op::Animate { .. }) => json!({}),
                (Some(task), _) => json!({"input_task_id": task}),
                (None, _) => {
                    json!({"model_url": format!("data:application/octet-stream;base64,{}", crate::api::base64(&model(workspace, session, source_id)?))})
                }
            };
            let path = match op {
                Op::Texture { prompt } => {
                    body["text_style_prompt"] = prompt.clone().into();
                    body["enable_pbr"] = true.into();
                    "/openapi/v1/retexture"
                }
                Op::Rig { height } => {
                    body["height_meters"] = (*height).into();
                    "/openapi/v1/rigging"
                }
                Op::Animate { action } => {
                    body["rig_task_id"] =
                        source.remote.first().cloned().context("the rigged model has no Meshy task")?.into();
                    body["action_id"] = MESHY_ACTIONS
                        .iter()
                        .find(|(name, _)| name == action)
                        .map(|(_, id)| *id)
                        .context("unknown animation")?
                        .into();
                    "/openapi/v1/animations"
                }
            };
            let value = post(workspace, mesh.provider, endpoint(MESHY, path)?, body).await?;
            value["result"].as_str().map(str::to_string).context("Meshy did not return a task id")
        }
        Provider::Tripo => {
            let input = match task {
                Some(task) => task,
                None => {
                    let part = netwrd::compat::multipart::Part::bytes(model(workspace, session, source_id)?)
                        .file_name("model.glb")
                        .mime_str("model/gltf-binary")?;
                    tripo_upload(workspace, part).await?
                }
            };
            let (path, body) = match op {
                Op::Texture { prompt } => {
                    ("/models/texture", json!({"input": input, "text_prompt": prompt, "pbr": true}))
                }
                Op::Rig { .. } => ("/animations/rig", json!({"input": input, "out_format": "glb"})),
                Op::Animate { action } => (
                    "/animations/retarget",
                    json!({"input": input, "animation": format!("preset:{action}"), "out_format": "glb", "bake_animation": true}),
                ),
            };
            let value = post(workspace, mesh.provider, endpoint(TRIPO, path)?, body).await?;
            value["data"]["task_id"].as_str().map(str::to_string).context("Tripo did not return a task id")
        }
        Provider::Cascade | Provider::Local | Provider::Fal => bail!("this model is not made by Meshy or Tripo"),
    }
}

enum Poll {
    Waiting(u8),
    Done(String),
}

async fn poll(workspace: &Path, provider: Provider, op: Option<&Op>, task: &str, image: bool) -> Result<Poll> {
    ensure!(
        !task.is_empty()
            && task.len() <= 128
            && task.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "the service returned an unusable task id"
    );
    match provider {
        Provider::Meshy => {
            let path = match op {
                Some(Op::Texture { .. }) => format!("/openapi/v1/retexture/{task}"),
                Some(Op::Rig { .. }) => format!("/openapi/v1/rigging/{task}"),
                Some(Op::Animate { .. }) => format!("/openapi/v1/animations/{task}"),
                None if image => format!("/openapi/v1/image-to-3d/{task}"),
                None => format!("/openapi/v2/text-to-3d/{task}"),
            };
            let value = get(workspace, provider, endpoint(MESHY, &path)?).await?;
            let glb = match op {
                Some(Op::Rig { .. }) => &value["result"]["rigged_character_glb_url"],
                Some(Op::Animate { .. }) => &value["result"]["animation_glb_url"],
                _ => &value["model_urls"]["glb"],
            };
            match value["status"].as_str().unwrap_or_default() {
                "SUCCEEDED" => Ok(Poll::Done(glb.as_str().context("Meshy finished without a GLB file")?.to_string())),
                "FAILED" | "CANCELED" => bail!(
                    "Meshy could not make the model: {}",
                    value["task_error"]["message"].as_str().filter(|m| !m.is_empty()).unwrap_or("no reason given")
                ),
                _ => Ok(Poll::Waiting(value["progress"].as_u64().unwrap_or(0).min(100) as u8)),
            }
        }
        Provider::Tripo => {
            let value = get(workspace, provider, endpoint(TRIPO, &format!("/tasks/{task}"))?).await?;
            let data = &value["data"];
            match data["status"].as_str().unwrap_or_default() {
                "success" => {
                    let output = &data["output"];
                    let url = ["pbr_model_url", "model_url", "pbr_model", "model"]
                        .iter()
                        .find_map(|k| output[*k].as_str())
                        .context("Tripo finished without a model file")?;
                    Ok(Poll::Done(url.to_string()))
                }
                "failed" | "cancelled" | "banned" | "expired" | "unknown" => {
                    bail!("Tripo could not make the model ({})", data["status"].as_str().unwrap_or_default())
                }
                _ => Ok(Poll::Waiting(data["progress"].as_u64().unwrap_or(0).min(100) as u8)),
            }
        }
        Provider::Cascade | Provider::Local | Provider::Fal => bail!("this model is not made by Meshy or Tripo"),
    }
}

async fn download(workspace: &Path, raw: &str) -> Result<Vec<u8>> {
    let url = Url::parse(raw).context("the service returned an unreadable download link")?;
    checked(workspace, &url)?;
    let response = network::client(Destination::Public).get(url).timeout(Duration::from_secs(600)).send().await?;
    network::read_limited(network::ensure_success(response).await?, MAX_MODEL_BYTES).await
}

async fn wait(
    workspace: &Path,
    session: &str,
    mesh: &Mesh,
    task: &str,
    image: bool,
    stage: (&str, u8, u8),
    notify: &(dyn Fn(&Mesh) + Send + Sync),
) -> Result<String> {
    let started = std::time::Instant::now();
    loop {
        ensure!(started.elapsed() < DEADLINE, "the 3D service did not finish within 30 minutes");
        match poll(workspace, mesh.provider, mesh.op.as_ref(), task, image).await? {
            Poll::Done(url) => return Ok(url),
            Poll::Waiting(progress) => {
                let overall = stage.1 + ((stage.2 - stage.1) as u32 * progress as u32 / 100) as u8;
                if let Ok(updated) = change(workspace, session, &mesh.id, |m| {
                    m.stage = stage.0.to_string();
                    m.progress = overall;
                }) {
                    notify(&updated);
                }
            }
        }
        tokio::time::sleep(POLL).await;
    }
}

static STOPS: Mutex<Vec<(String, std::sync::Arc<std::sync::atomic::AtomicBool>)>> = Mutex::new(Vec::new());
static LOCAL: Mutex<()> = Mutex::new(());

pub fn stop(id: &str) -> bool {
    let stops = STOPS.lock().unwrap_or_else(|e| e.into_inner());
    stops
        .iter()
        .filter(|(i, _)| i == id)
        .map(|(_, flag)| flag.store(true, std::sync::atomic::Ordering::Relaxed))
        .count()
        > 0
}

struct Relay {
    tx: tokio::sync::mpsc::UnboundedSender<(String, u8)>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    last: Mutex<(String, u8)>,
}

impl crate::shapegen::Watch for Relay {
    fn stage(&self, name: &str, progress: u8) {
        let (from, to) = match name {
            "loading the model" => (0, 3),
            "reading the picture" => (3, 12),
            "shaping" => (12, 72),
            "carving the shape" => (72, 96),
            _ => (96, 99),
        };
        let overall = from + ((to - from) as u32 * progress.min(100) as u32 / 100) as u8;
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if last.0 != name || last.1 != overall {
            *last = (name.to_string(), overall);
            let _ = self.tx.send((name.to_string(), overall));
        }
    }

    fn cancelled(&self) -> bool {
        self.stop.load(std::sync::atomic::Ordering::Relaxed)
    }
}

async fn local(
    workspace: &Path,
    session: &str,
    mesh: &Mesh,
    image: Option<&Path>,
    notify: &(dyn Fn(&Mesh) + Send + Sync),
) -> Result<Vec<u8>> {
    let path = image.context("Cascade closed before this model finished; start it again")?;
    let (picture, _) = image_input(path)?;
    let options: crate::shapegen::Options = match mesh.settings.clone() {
        Some(value) => serde_json::from_value(value)?,
        None => Default::default(),
    };
    let dir = crate::shapegen::folder(workspace, mesh.model.as_deref().unwrap_or_default())?;
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    STOPS.lock().unwrap_or_else(|e| e.into_inner()).push((mesh.id.clone(), flag.clone()));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let relay = Relay { tx, stop: flag, last: Mutex::new((String::new(), 0)) };
    let mut job = tokio::task::spawn_blocking(move || {
        let _turn = LOCAL.lock().unwrap_or_else(|e| e.into_inner());
        crate::shapegen::generate(&dir, &picture, &options, &relay)
    });
    let outcome = loop {
        tokio::select! {
            Some((stage, progress)) = rx.recv() => {
                if let Ok(updated) = change(workspace, session, &mesh.id, |m| {
                    m.stage = stage;
                    m.progress = progress;
                }) {
                    notify(&updated);
                }
            }
            result = &mut job => break result,
        }
    };
    STOPS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(id, _)| id != &mesh.id);
    let (glb, report) = outcome??;
    let note = format!(
        "{} on {} in {:.0} s, {} steps, seed {}, {} triangles",
        report.model, report.device, report.seconds, report.steps, report.seed, report.triangles
    );
    let _ = change(workspace, session, &mesh.id, |m| {
        m.prompt = if m.prompt.is_empty() { note.clone() } else { format!("{} ({note})", m.prompt) }
    });
    Ok(glb)
}

fn fal_link(value: &Value) -> Result<String> {
    let url = Url::parse(value.as_str().context("fal did not return a queue link")?)?;
    ensure!(
        url.scheme() == "https" && url.host_str() == Some("queue.fal.run"),
        "fal returned a queue link on another host"
    );
    Ok(url.to_string())
}

async fn fal(
    workspace: &Path,
    session: &str,
    mesh: &Mesh,
    image: Option<&Path>,
    notify: &(dyn Fn(&Mesh) + Send + Sync),
) -> Result<Vec<u8>> {
    let model = FAL_MODELS
        .iter()
        .find(|m| Some(m.0) == mesh.model.as_deref())
        .context("this fal model is no longer offered")?;
    let mut remote = mesh.remote.clone();
    if remote.len() < 2 {
        let path = image.context("Cascade closed before the picture was sent; start this model again")?;
        let (bytes, kind) = image_input(path)?;
        let mut body = json!({ model.2: format!("data:image/{kind};base64,{}", crate::api::base64(&bytes)) });
        if model.2 == "input_image_url" {
            body["textured_mesh"] = mesh.textured.into();
        }
        let value = post(workspace, Provider::Fal, endpoint(FAL, model.0)?, body).await?;
        remote = vec![fal_link(&value["status_url"])?, fal_link(&value["response_url"])?];
        let stored = remote.clone();
        change(workspace, session, &mesh.id, |m| m.remote = stored)?;
    }
    let started = std::time::Instant::now();
    let mut progress = 5u8;
    loop {
        ensure!(started.elapsed() < DEADLINE, "fal did not finish within 30 minutes");
        let value = get(workspace, Provider::Fal, Url::parse(&remote[0])?).await?;
        let stage = match value["status"].as_str().unwrap_or_default() {
            "COMPLETED" => break,
            "IN_QUEUE" => "waiting in line",
            _ => {
                progress = (progress + 4).min(90);
                "shaping"
            }
        };
        if let Ok(updated) = change(workspace, session, &mesh.id, |m| {
            m.stage = stage.into();
            m.progress = progress;
        }) {
            notify(&updated);
        }
        tokio::time::sleep(POLL).await;
    }
    let result = get(workspace, Provider::Fal, Url::parse(&remote[1])?).await?;
    let url = ["model_glb", "model_mesh"]
        .iter()
        .find_map(|k| result[*k]["url"].as_str())
        .context("fal finished without a model file")?;
    download(workspace, url).await
}

async fn produce(
    workspace: &Path,
    session: &str,
    mesh: &Mesh,
    image: Option<&Path>,
    notify: &(dyn Fn(&Mesh) + Send + Sync),
) -> Result<Vec<u8>> {
    match mesh.provider {
        Provider::Local => return local(workspace, session, mesh, image, notify).await,
        Provider::Fal => return fal(workspace, session, mesh, image, notify).await,
        _ => {}
    }
    if let Some(op) = &mesh.op {
        let task = match mesh.remote.first() {
            Some(task) => task.clone(),
            None => {
                let task = start_op_remote(workspace, session, mesh, op).await?;
                let stored = vec![task.clone()];
                change(workspace, session, &mesh.id, |m| m.remote = stored)?;
                task
            }
        };
        let url = wait(workspace, session, mesh, &task, false, (op.stage(), 0, 95), notify).await?;
        return download(workspace, &url).await;
    }
    let mut remote = mesh.remote.clone();
    let from_image = image.is_some() || mesh.from_image;
    ensure!(
        !(remote.is_empty() && mesh.from_image && image.is_none()),
        "the app closed before the image was sent; start this model again"
    );
    let first = match remote.first() {
        Some(task) => task.clone(),
        None => {
            let task = start_remote(workspace, mesh, image, None).await?;
            remote.push(task.clone());
            let stored = remote.clone();
            change(workspace, session, &mesh.id, |m| m.remote = stored)?;
            task
        }
    };
    let refine = mesh.provider == Provider::Meshy && !from_image && mesh.textured;
    let url = if refine {
        if remote.len() < 2 {
            wait(workspace, session, mesh, &first, false, ("shaping", 0, 50), notify).await?;
            let second = start_remote(workspace, mesh, None, Some(&first)).await?;
            remote.push(second);
            let stored = remote.clone();
            change(workspace, session, &mesh.id, |m| m.remote = stored)?;
        }
        wait(workspace, session, mesh, &remote[1], false, ("texturing", 50, 95), notify).await?
    } else {
        wait(workspace, session, mesh, &first, from_image, ("shaping", 0, 95), notify).await?
    };
    download(workspace, &url).await
}

pub async fn run(
    workspace: &Path,
    session: &str,
    id: &str,
    image: Option<PathBuf>,
    notify: &(dyn Fn(&Mesh) + Send + Sync),
) {
    let Ok(mesh) = list(workspace, session).map(|all| all.into_iter().find(|m| m.id == id)) else { return };
    let Some(mesh) = mesh else { return };
    let outcome = match produce(workspace, session, &mesh, image.as_deref(), notify).await {
        Ok(bytes) => store_model(workspace, session, id, &bytes).map(|_| bytes.len()),
        Err(error) => Err(error),
    };
    let updated = change(workspace, session, id, |m| match outcome {
        Ok(size) => {
            m.status = Status::Ready;
            m.progress = 100;
            m.stage = "ready".into();
            m.bytes = size;
        }
        Err(error) => {
            m.status = Status::Failed;
            m.error = Some(format!("{error:#}").chars().take(400).collect());
        }
    });
    if let Ok(updated) = updated {
        notify(&updated);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_files_that_are_not_glb() {
        assert!(check_glb(b"not a model at all, clearly").is_err());
        let json = br#"{"asset":{"version":"2.0"}}"#;
        let mut glb = Vec::new();
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&((20 + json.len()) as u32).to_le_bytes());
        glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"JSON");
        glb.extend_from_slice(json);
        assert!(check_glb(&glb).is_ok());
    }
}
