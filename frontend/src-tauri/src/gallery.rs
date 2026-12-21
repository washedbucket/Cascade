//! The media gallery's commands: pictures, videos, music and voice made in Cascade, served to the interface through the
//! gallery scheme, with editing and clip tools.

use cascade_cli::gallery::{self, ClipOp, Item, Region};
use std::io::{Read, Seek, SeekFrom};
use tauri::http::{Request, Response};
use tauri::{AppHandle, UriSchemeResponder};
use tauri_plugin_dialog::DialogExt;

pub const SCHEME: &str = "media";
const CHUNK: u64 = 4 << 20;

fn text(error: anyhow::Error) -> String {
    format!("{error:#}")
}

fn workspace() -> Result<std::path::PathBuf, String> {
    crate::turns::workspace().map_err(text)
}

fn answer(status: u16, content_type: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("content-type", content_type)
        .header("x-content-type-options", "nosniff")
        .body(body)
        .unwrap_or_default()
}

fn clip_type(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or_default() {
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "ogg" => "audio/ogg",
        "opus" => "audio/ogg",
        "flac" => "audio/flac",
        _ => "video/mp4",
    }
}

fn serve(request: &Request<Vec<u8>>) -> anyhow::Result<Response<Vec<u8>>> {
    let parts: Vec<&str> = request.uri().path().split('/').filter(|p| !p.is_empty()).collect();
    anyhow::ensure!(parts.len() == 2, "not found");
    let workspace = crate::turns::workspace()?;
    let item = gallery::find(&workspace, parts[0], parts[1])?;
    if item.kind == gallery::Kind::Image {
        let bytes = gallery::image(&workspace, parts[0], parts[1])?;
        let kind = gallery::image_kind(&bytes)?;
        return Ok(answer(200, &format!("image/{kind}"), bytes));
    }
    let path = gallery::clip_path(&workspace, parts[0], parts[1])?;
    let size = std::fs::metadata(&path)?.len();
    let range =
        request.headers().get("range").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("bytes=")).and_then(
            |v| {
                let (a, b) = v.split_once('-')?;
                let start: u64 = a.parse().ok()?;
                let end: u64 =
                    if b.is_empty() { (start + CHUNK - 1).min(size - 1) } else { b.parse::<u64>().ok()?.min(size - 1) };
                (start <= end && start < size).then_some((start, end.min(start + CHUNK - 1)))
            },
        );
    let (start, end) = range.unwrap_or((0, (CHUNK - 1).min(size.saturating_sub(1))));
    let mut file = std::fs::File::open(&path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut body = vec![0u8; (end - start + 1) as usize];
    file.read_exact(&mut body)?;
    Ok(Response::builder()
        .status(206)
        .header("content-type", clip_type(&path))
        .header("accept-ranges", "bytes")
        .header("content-range", format!("bytes {start}-{end}/{size}"))
        .header("content-length", body.len().to_string())
        .header("x-content-type-options", "nosniff")
        .body(body)?)
}

pub fn protocol(webview: &str, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    if webview != "main" {
        responder.respond(answer(404, "text/plain", Vec::new()));
        return;
    }
    std::thread::spawn(move || {
        let response =
            serve(&request).unwrap_or_else(|e| answer(404, "text/plain; charset=utf-8", format!("{e:#}").into_bytes()));
        responder.respond(response);
    });
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn media_list(session_id: String) -> Result<Vec<Item>, String> {
    gallery::list(&workspace()?, &session_id).map_err(text)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn media_remove(session_id: String, id: String) -> Result<Vec<Item>, String> {
    gallery::remove(&workspace()?, &session_id, &id).map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn media_add(app: AppHandle, session_id: String) -> Result<Option<Item>, String> {
    let picker = app.dialog().file().set_title("Add a picture, video or sound to this chat").add_filter(
        "Pictures, videos and sounds",
        &[
            "png", "jpg", "jpeg", "webp", "mp4", "mov", "webm", "mkv", "m4v", "mp3", "wav", "m4a", "aac", "ogg",
            "opus", "flac",
        ],
    );
    let Some(chosen) =
        tauri::async_runtime::spawn_blocking(move || picker.blocking_pick_file()).await.map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let path = chosen.into_path().map_err(|e| e.to_string())?;
    let workspace = workspace()?;
    let title = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        let is_clip = path.extension().and_then(|e| e.to_str()).is_some_and(|e| gallery::clip_kind(e).is_some());
        if is_clip {
            gallery::add_clip(&workspace, &session_id, &path, &title, "", None)
        } else {
            let bytes = std::fs::read(&path)?;
            gallery::add_image(&workspace, &session_id, &title, "", &bytes, None)
        }
    })
    .await
    .map_err(|e| e.to_string())?
    .map(Some)
    .map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn media_create(session_id: String, prompt: String, size: Option<String>) -> Result<Item, String> {
    let workspace = workspace()?;
    let provider = cascade_cli::api::image_provider(&workspace)
        .ok_or("add an OpenAI provider under Models & API to draw pictures")?;
    let picture = cascade_cli::api::draw_image_sized(
        &workspace,
        Some(&provider),
        &prompt,
        size.as_deref().unwrap_or("1024x1024"),
    )
    .await
    .map_err(text)?;
    gallery::add_image(&workspace, &session_id, &prompt.chars().take(60).collect::<String>(), &prompt, &picture, None)
        .map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn media_edit(
    session_id: String,
    id: String,
    prompt: String,
    region: Option<Region>,
) -> Result<Item, String> {
    let workspace = workspace()?;
    let provider = cascade_cli::api::image_provider(&workspace)
        .ok_or("add an OpenAI provider under Models & API to edit pictures")?;
    let original = gallery::image(&workspace, &session_id, &id).map_err(text)?;
    let (picture, mask) =
        gallery::mask(&original, region.unwrap_or(Region { x: 0.0, y: 0.0, w: 1.0, h: 1.0 })).map_err(text)?;
    let mask = region.map(|_| mask);
    let edited =
        cascade_cli::api::edit_image(&workspace, Some(&provider), picture, mask, &prompt).await.map_err(text)?;
    let source = gallery::find(&workspace, &session_id, &id).map_err(text)?;
    gallery::add_image(&workspace, &session_id, &format!("{} \u{b7} edited", source.title), &prompt, &edited, Some(&id))
        .map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn media_clip(session_id: String, id: String, op: ClipOp) -> Result<Item, String> {
    let workspace = workspace()?;
    tauri::async_runtime::spawn_blocking(move || gallery::edit_clip(&workspace, &session_id, &id, &op))
        .await
        .map_err(|e| e.to_string())?
        .map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn media_film(
    session_id: String,
    prompt: String,
    seconds: Option<u32>,
    size: Option<String>,
) -> Result<Item, String> {
    let workspace = workspace()?;
    let provider = cascade_cli::api::image_provider(&workspace)
        .ok_or("add an OpenAI provider under Models & API to film videos")?;
    let clip = cascade_cli::api::film(
        &workspace,
        Some(&provider),
        &prompt,
        seconds.unwrap_or(8),
        size.as_deref().unwrap_or("1280x720"),
    )
    .await
    .map_err(text)?;
    gallery::add_clip_bytes(
        &workspace,
        &session_id,
        &clip,
        "mp4",
        &prompt.chars().take(60).collect::<String>(),
        &prompt,
    )
    .map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn media_sound(
    session_id: String,
    prompt: String,
    seconds: Option<f64>,
    music: bool,
    instrumental: Option<bool>,
) -> Result<Item, String> {
    let workspace = workspace()?;
    let sound = if music {
        cascade_cli::api::compose(&workspace, &prompt, seconds.unwrap_or(60.0), instrumental.unwrap_or(false)).await
    } else {
        cascade_cli::api::sound_effect(&workspace, &prompt, seconds).await
    }
    .map_err(text)?;
    let extension = gallery::sound_extension(&sound).map_err(text)?;
    gallery::add_clip_bytes(
        &workspace,
        &session_id,
        &sound,
        extension,
        &prompt.chars().take(60).collect::<String>(),
        &prompt,
    )
    .map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn media_voice(session_id: String, text: String) -> Result<Item, String> {
    let workspace = workspace()?;
    gallery::voice_memo(&workspace, &session_id, &text, &text.chars().take(40).collect::<String>())
        .await
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn media_tools() -> serde_json::Value {
    let workspace = crate::turns::workspace().ok();
    let images = workspace.as_deref().and_then(cascade_cli::api::image_provider).is_some();
    serde_json::json!({
        "edit": true,
        "images": images,
        "films": images,
        "sounds": workspace.as_deref().and_then(cascade_cli::api::sound_provider).is_some(),
        "voice": workspace.as_deref().is_some_and(|w| cascade_cli::voice::check_speech(w).is_ok()),
    })
}

/// A code block or an artifact saved as a file the user names: Markdown, Python, HTML or any other text.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_text(app: AppHandle, name: String, content: String) -> Result<bool, String> {
    let picker = app.dialog().file().set_title("Save").set_file_name(name);
    let Some(chosen) =
        tauri::async_runtime::spawn_blocking(move || picker.blocking_save_file()).await.map_err(|e| e.to_string())?
    else {
        return Ok(false);
    };
    std::fs::write(chosen.into_path().map_err(|e| e.to_string())?, content).map_err(|e| e.to_string())?;
    Ok(true)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn media_export(app: AppHandle, session_id: String, id: String) -> Result<bool, String> {
    let workspace = workspace()?;
    let item = gallery::find(&workspace, &session_id, &id).map_err(text)?;
    let extension = if item.kind == gallery::Kind::Image {
        if item.extension == "jpeg" { "jpg".to_string() } else { item.extension.clone() }
    } else {
        item.extension.clone()
    };
    let name: String = item
        .title
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .take(60)
        .collect::<String>()
        .trim()
        .to_string();
    let picker = app
        .dialog()
        .file()
        .set_title("Save")
        .set_file_name(format!("{}.{extension}", if name.is_empty() { "media" } else { &name }));
    let Some(chosen) =
        tauri::async_runtime::spawn_blocking(move || picker.blocking_save_file()).await.map_err(|e| e.to_string())?
    else {
        return Ok(false);
    };
    let target = chosen.into_path().map_err(|e| e.to_string())?;
    match item.kind {
        gallery::Kind::Image => std::fs::write(target, gallery::image(&workspace, &session_id, &id).map_err(text)?)
            .map_err(|e| e.to_string())?,
        gallery::Kind::Video | gallery::Kind::Audio => {
            std::fs::copy(gallery::clip_path(&workspace, &session_id, &id).map_err(text)?, target)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(true)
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
        .command("media_list", |args, _app| host::reply(media_list(host::arg::<String>(&args, "session_id")?)))
        .command("media_remove", |args, _app| {
            host::reply(media_remove(host::arg::<String>(&args, "session_id")?, host::arg::<String>(&args, "id")?))
        })
        .command("media_create", |args, _app| {
            host::reply(host::block_on(media_create(
                host::arg::<String>(&args, "session_id")?,
                host::arg::<String>(&args, "prompt")?,
                host::arg::<Option<String>>(&args, "size")?,
            )))
        })
        .command("media_edit", |args, _app| {
            host::reply(host::block_on(media_edit(
                host::arg::<String>(&args, "session_id")?,
                host::arg::<String>(&args, "id")?,
                host::arg::<String>(&args, "prompt")?,
                host::arg::<Option<Region>>(&args, "region")?,
            )))
        })
        .command("media_clip", |args, _app| {
            host::reply(host::block_on(media_clip(
                host::arg::<String>(&args, "session_id")?,
                host::arg::<String>(&args, "id")?,
                host::arg::<ClipOp>(&args, "op")?,
            )))
        })
        .command("media_film", |args, _app| {
            host::reply(host::block_on(media_film(
                host::arg::<String>(&args, "session_id")?,
                host::arg::<String>(&args, "prompt")?,
                host::arg::<Option<u32>>(&args, "seconds")?,
                host::arg::<Option<String>>(&args, "size")?,
            )))
        })
        .command("media_sound", |args, _app| {
            host::reply(host::block_on(media_sound(
                host::arg::<String>(&args, "session_id")?,
                host::arg::<String>(&args, "prompt")?,
                host::arg::<Option<f64>>(&args, "seconds")?,
                host::arg::<bool>(&args, "music")?,
                host::arg::<Option<bool>>(&args, "instrumental")?,
            )))
        })
        .command("media_voice", |args, _app| {
            host::reply(host::block_on(media_voice(
                host::arg::<String>(&args, "session_id")?,
                host::arg::<String>(&args, "text")?,
            )))
        })
        .command("media_tools", |_args, _app| host::json(media_tools()))
}
