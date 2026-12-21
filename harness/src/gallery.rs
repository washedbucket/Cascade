//! The media gallery: pictures, videos, music and voice made in Cascade, with the instructions that let the assistant
//! make them and the edits it can apply to clips.

use crate::clipedit;
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PURPOSE: &str = "media";
const INDEX_BYTES: u64 = 1 << 20;
const MAX_ITEMS: usize = 300;
pub const MAX_IMAGE: usize = 40 << 20;
pub const MAX_VIDEO: u64 = 4 << 30;
const VIDEO_TYPES: [&str; 5] = ["mp4", "mov", "webm", "mkv", "m4v"];
const AUDIO_TYPES: [&str; 7] = ["mp3", "wav", "m4a", "aac", "ogg", "opus", "flac"];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Image,
    Video,
    Audio,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub extension: String,
    pub bytes: u64,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    pub created: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
pub struct Region {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ClipOp {
    Cut {
        start: f64,
        end: f64,
    },
    Keep {
        start: f64,
        end: f64,
    },
    Mute {
        start: f64,
        end: f64,
    },
    Volume {
        start: f64,
        end: f64,
        decibels: f32,
    },
    Speed {
        factor: f64,
    },
    Frame {
        at: f64,
    },
    FadeIn {
        seconds: f64,
    },
    FadeOut {
        seconds: f64,
    },
    Normalize,
    Denoise,
    StripAudio,
    ExtractAudio,
    Soundtrack {
        track: String,
        #[serde(default)]
        at: f64,
        #[serde(default)]
        decibels: f32,
        #[serde(default)]
        replace: bool,
    },
}

pub const INSTRUCTIONS: &str = "You can make and change pictures, videos and sounds in this chat's media. Every item has a 16 character id, shown in the chat's media list and in results.\n<tool name=\"video_edit\">{\"video\": \"0123456789abcdef\", \"op\": \"cut\", \"start\": 12.5, \"end\": 18}</tool> edits a video on this computer.\n<tool name=\"audio_edit\">{\"audio\": \"0123456789abcdef\", \"op\": \"volume\", \"start\": 3, \"end\": 9, \"decibels\": -12}</tool> edits a sound the same way.\nOps: cut removes the time range, keep keeps only it, mute silences it, volume {start, end, decibels -40 to 20} makes that range louder or quieter, speed {factor 0.5-2}, fade_in and fade_out {seconds}, normalize evens out loudness, denoise removes steady background noise, soundtrack {track: another sound or video id, at: seconds, decibels, replace} lays that sound over this one or, with replace, puts it instead of a video's sound. Video only: frame {at} saves one picture, strip_audio removes the sound, extract_audio makes a sound item from it. Each edit makes a new item and keeps the original.";

pub const IMAGE_INSTRUCTIONS: &str = "<tool name=\"image_create\">{\"prompt\": \"a watercolor fox in morning fog\", \"size\": \"1024x1024\", \"title\": \"Fox\"}</tool> draws a picture with this provider's image model; size is 1024x1024, 1536x1024 (wide), 1024x1536 (tall) or auto.\n<tool name=\"image_edit\">{\"image\": \"0123456789abcdef\", \"prompt\": \"replace the cup with a glass of water\", \"region\": {\"x\": 0.4, \"y\": 0.5, \"w\": 0.2, \"h\": 0.3}}</tool> changes a picture; region is the part to change as fractions of the width and height from the top-left, and without it the whole picture may change. Write prompts that describe the result, not the steps. Each edit makes a new picture and keeps the original.";

pub const FILM_INSTRUCTIONS: &str = "<tool name=\"video_create\">{\"prompt\": \"slow dolly shot of a lighthouse at dusk, waves below, warm light\", \"seconds\": 8, \"size\": \"1280x720\"}</tool> films a short video with this provider's video model; seconds is 4, 8 or 12 and size is 1280x720 or 720x1280. Describe the shot, subject, motion, light and sound. It takes a few minutes.";

pub const MUSIC_INSTRUCTIONS: &str = "<tool name=\"music_create\">{\"prompt\": \"calm lo-fi piano with soft rain, 80 bpm\", \"seconds\": 60, \"instrumental\": true}</tool> composes music (10 to 300 seconds) with the sound provider set up under Models & API.\n<tool name=\"sound_create\">{\"prompt\": \"a heavy wooden door creaks open\", \"seconds\": 3}</tool> makes a short sound effect (1 to 22 seconds). Music and effects are for listening; a spoken message is a voice memo.";

pub const VOICE_INSTRUCTIONS: &str = "You can answer with a voice message. When the user asks you to say something out loud, to send a voice note or voice memo, or to answer by voice, call <tool name=\"voice_memo\">{\"text\": \"Hi! Here is the short version: the report is ready and the numbers look good.\", \"title\": \"Report ready\"}</tool>; Cascade speaks the text with the user's voice settings and attaches it to your reply as a playable voice message. Write the text the way a person would say it: natural sentences in the user's language, no markdown, lists, code or links. Do not use it unless the user asks for voice.";

#[derive(Debug, Clone, Deserialize)]
pub struct CreateArgs {
    pub prompt: String,
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EditArgs {
    pub image: String,
    pub prompt: String,
    #[serde(default)]
    pub region: Option<Region>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ClipArgs {
    #[serde(alias = "video", alias = "audio")]
    pub clip: String,
    #[serde(flatten)]
    pub op: ClipOp,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FilmArgs {
    pub prompt: String,
    #[serde(default)]
    pub seconds: Option<u32>,
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SoundArgs {
    pub prompt: String,
    #[serde(default)]
    pub seconds: Option<f64>,
    #[serde(default)]
    pub instrumental: Option<bool>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VoiceArgs {
    pub text: String,
    #[serde(default)]
    pub title: Option<String>,
}

pub fn describe(item: &Item) -> String {
    match item.kind {
        Kind::Image => format!("picture {} \"{}\" {}x{}", item.id, item.title, item.width, item.height),
        Kind::Video => format!("video {} \"{}\" {:.1} MB", item.id, item.title, item.bytes as f64 / 1048576.0),
        Kind::Audio => format!("sound {} \"{}\" {:.1} MB", item.id, item.title, item.bytes as f64 / 1048576.0),
    }
}

static LOCK: Mutex<()> = Mutex::new(());

fn dir(workspace: &Path, session: &str) -> PathBuf {
    workspace.join(".cascade").join("media").join(session)
}

fn valid_id(id: &str) -> Result<()> {
    ensure!(id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()), "invalid media id");
    Ok(())
}

fn new_id() -> Result<String> {
    Ok(crate::vault::random_bytes::<8>()?.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn list(workspace: &Path, session: &str) -> Result<Vec<Item>> {
    crate::session::validate_id(session)?;
    let file = dir(workspace, session).join("index");
    if !file.exists() {
        return Ok(Vec::new());
    }
    let key = crate::vault::master_key(workspace)?;
    Ok(serde_json::from_slice(&crate::vault::open(
        &key,
        PURPOSE,
        session,
        &crate::vault::read_bounded(&file, INDEX_BYTES)?,
    )?)?)
}

fn save(workspace: &Path, session: &str, items: &[Item]) -> Result<()> {
    let folder = dir(workspace, session);
    std::fs::create_dir_all(&folder)?;
    let key = crate::vault::master_key(workspace)?;
    crate::config::write_atomic(
        &folder.join("index"),
        &crate::vault::seal(&key, PURPOSE, session, &serde_json::to_vec(items)?)?,
    )
}

pub fn find(workspace: &Path, session: &str, id: &str) -> Result<Item> {
    valid_id(id)?;
    list(workspace, session)?
        .into_iter()
        .find(|i| i.id == id)
        .context("that picture or video is no longer in this chat")
}

fn push(workspace: &Path, session: &str, item: Item) -> Result<Item> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut items = list(workspace, session)?;
    items.push(item.clone());
    if items.len() > MAX_ITEMS {
        let extra = items.len() - MAX_ITEMS;
        for gone in items.drain(..extra) {
            let _ = std::fs::remove_file(file_of(workspace, session, &gone));
        }
    }
    save(workspace, session, &items)?;
    Ok(item)
}

fn file_of(workspace: &Path, session: &str, item: &Item) -> PathBuf {
    match item.kind {
        Kind::Image => dir(workspace, session).join(&item.id),
        Kind::Video | Kind::Audio => dir(workspace, session).join(format!("{}.{}", item.id, item.extension)),
    }
}

pub fn image_kind(bytes: &[u8]) -> Result<&'static str> {
    Ok(if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        "jpeg"
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        bail!("use a PNG, JPEG or WebP picture")
    })
}

pub fn add_image(
    workspace: &Path,
    session: &str,
    title: &str,
    prompt: &str,
    bytes: &[u8],
    source: Option<&str>,
) -> Result<Item> {
    crate::session::validate_id(session)?;
    ensure!(bytes.len() <= MAX_IMAGE, "pictures are at most 40 MB");
    let extension = image_kind(bytes)?;
    let (width, height) =
        image::load_from_memory(bytes).map(|i| (i.width(), i.height())).context("the picture cannot be read")?;
    let id = new_id()?;
    let key = crate::vault::master_key(workspace)?;
    std::fs::create_dir_all(dir(workspace, session))?;
    crate::config::write_atomic(
        &dir(workspace, session).join(&id),
        &crate::vault::seal(&key, PURPOSE, &format!("{session}/{id}"), bytes)?,
    )?;
    let title: String = title.chars().filter(|c| !c.is_control()).take(80).collect::<String>().trim().to_string();
    push(
        workspace,
        session,
        Item {
            id,
            kind: Kind::Image,
            title: if title.is_empty() { "Picture".into() } else { title },
            prompt: prompt.chars().take(2000).collect(),
            source: source.map(str::to_string),
            extension: extension.into(),
            bytes: bytes.len() as u64,
            width,
            height,
            created: Utc::now(),
        },
    )
}

pub fn image(workspace: &Path, session: &str, id: &str) -> Result<Vec<u8>> {
    let item = find(workspace, session, id)?;
    ensure!(item.kind == Kind::Image, "that item is a video");
    let key = crate::vault::master_key(workspace)?;
    let sealed = crate::vault::read_bounded(&dir(workspace, session).join(id), MAX_IMAGE as u64 + 4096)?;
    Ok(crate::vault::open(&key, PURPOSE, &format!("{session}/{id}"), &sealed)?.to_vec())
}

pub fn clip_kind(extension: &str) -> Option<Kind> {
    let extension = extension.to_ascii_lowercase();
    if VIDEO_TYPES.contains(&extension.as_str()) {
        Some(Kind::Video)
    } else if AUDIO_TYPES.contains(&extension.as_str()) {
        Some(Kind::Audio)
    } else {
        None
    }
}

fn clean_title(title: &str, fallback: &str) -> String {
    let title: String = title.chars().filter(|c| !c.is_control()).take(80).collect::<String>().trim().to_string();
    if title.is_empty() { fallback.into() } else { title }
}

pub fn add_clip(
    workspace: &Path,
    session: &str,
    from: &Path,
    title: &str,
    prompt: &str,
    source: Option<&str>,
) -> Result<Item> {
    crate::session::validate_id(session)?;
    let extension = from.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
    let kind = clip_kind(&extension)
        .context("use an MP4, MOV, WebM, MKV or M4V video, or an MP3, WAV, M4A, AAC, OGG, Opus or FLAC sound")?;
    let meta = std::fs::metadata(from).with_context(|| format!("{} cannot be read", from.display()))?;
    ensure!(meta.is_file() && meta.len() <= MAX_VIDEO, "videos and sounds are at most 4 GB");
    let id = new_id()?;
    std::fs::create_dir_all(dir(workspace, session))?;
    let target = dir(workspace, session).join(format!("{id}.{extension}"));
    std::fs::copy(from, &target)?;
    let fallback = if kind == Kind::Video { "Video" } else { "Sound" };
    push(
        workspace,
        session,
        Item {
            id,
            kind,
            title: clean_title(title, fallback),
            prompt: prompt.chars().take(2000).collect(),
            source: source.map(str::to_string),
            extension,
            bytes: meta.len(),
            width: 0,
            height: 0,
            created: Utc::now(),
        },
    )
}

pub fn add_clip_bytes(
    workspace: &Path,
    session: &str,
    bytes: &[u8],
    extension: &str,
    title: &str,
    prompt: &str,
) -> Result<Item> {
    add_clip_bytes_with(workspace, session, bytes, extension, title, prompt, None)
}

fn add_clip_bytes_from(
    workspace: &Path,
    session: &str,
    bytes: &[u8],
    extension: &str,
    title: &str,
    source: Option<&str>,
) -> Result<Item> {
    add_clip_bytes_with(workspace, session, bytes, extension, title, "", source)
}

fn add_clip_bytes_with(
    workspace: &Path,
    session: &str,
    bytes: &[u8],
    extension: &str,
    title: &str,
    prompt: &str,
    source: Option<&str>,
) -> Result<Item> {
    crate::session::validate_id(session)?;
    ensure!(clip_kind(extension).is_some(), "unknown media type {extension}");
    std::fs::create_dir_all(dir(workspace, session))?;
    let temp = dir(workspace, session).join(format!("made-{}.{}", new_id()?, extension.to_ascii_lowercase()));
    std::fs::write(&temp, bytes)?;
    let made = add_clip(workspace, session, &temp, title, prompt, source);
    let _ = std::fs::remove_file(&temp);
    made
}

pub fn sound_extension(bytes: &[u8]) -> Result<&'static str> {
    Ok(if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
        "wav"
    } else if bytes.starts_with(b"ID3") || (bytes.len() > 1 && bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0) {
        "mp3"
    } else if bytes.starts_with(b"OggS") {
        "ogg"
    } else if bytes.starts_with(b"fLaC") {
        "flac"
    } else if bytes.get(4..8) == Some(b"ftyp") {
        "m4a"
    } else {
        bail!("the sound came back in an unknown format")
    })
}

pub fn clip_path(workspace: &Path, session: &str, id: &str) -> Result<PathBuf> {
    let item = find(workspace, session, id)?;
    ensure!(item.kind != Kind::Image, "that item is a picture");
    Ok(file_of(workspace, session, &item))
}

pub fn remove(workspace: &Path, session: &str, id: &str) -> Result<Vec<Item>> {
    valid_id(id)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut items = list(workspace, session)?;
    if let Some(item) = items.iter().find(|i| i.id == id) {
        let _ = std::fs::remove_file(file_of(workspace, session, item));
    }
    items.retain(|i| i.id != id);
    save(workspace, session, &items)?;
    Ok(items)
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
    let items = list(workspace, from)?;
    if items.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(dir(workspace, to))?;
    let key = crate::vault::master_key(workspace)?;
    for item in &items {
        match item.kind {
            Kind::Image => {
                let bytes = image(workspace, from, &item.id)?;
                crate::config::write_atomic(
                    &dir(workspace, to).join(&item.id),
                    &crate::vault::seal(&key, PURPOSE, &format!("{to}/{}", item.id), &bytes)?,
                )?;
            }
            Kind::Video | Kind::Audio => {
                std::fs::copy(file_of(workspace, from, item), file_of(workspace, to, item))?;
            }
        }
    }
    save(workspace, to, &items)
}

pub fn mask(bytes: &[u8], region: Region) -> Result<(Vec<u8>, Vec<u8>)> {
    ensure!(
        [region.x, region.y, region.w, region.h].iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v))
            && region.w > 0.0
            && region.h > 0.0,
        "the selection must lie inside the picture"
    );
    let picture = image::load_from_memory(bytes).context("the picture cannot be read")?.to_rgba8();
    let (w, h) = picture.dimensions();
    let x0 = (region.x * w as f32).floor() as u32;
    let y0 = (region.y * h as f32).floor() as u32;
    let x1 = ((region.x + region.w) * w as f32).ceil().min(w as f32) as u32;
    let y1 = ((region.y + region.h) * h as f32).ceil().min(h as f32) as u32;
    let mut mask = image::RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 255]));
    for y in y0..y1 {
        for x in x0..x1 {
            mask.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
        }
    }
    let encode = |img: &image::RgbaImage| -> Result<Vec<u8>> {
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)?;
        Ok(out)
    };
    Ok((encode(&picture)?, encode(&mask)?))
}

pub fn output_of(op: &ClipOp, kind: Kind) -> (Kind, &'static str) {
    match (op, kind) {
        (ClipOp::Frame { .. }, _) => (Kind::Image, "png"),
        (ClipOp::ExtractAudio, _) | (_, Kind::Audio) => (Kind::Audio, "m4a"),
        _ => (Kind::Video, "webm"),
    }
}

/// Applies an edit to a decoded clip; `track` is the sound a soundtrack edit lays over it. Returns the new file's
/// bytes in the format [`output_of`] names.
pub fn apply(op: &ClipOp, kind: Kind, mut clip: clipedit::Clip, track: Option<&clipedit::Sound>) -> Result<Vec<u8>> {
    ensure!(kind != Kind::Image, "that item is a picture");
    let video = kind == Kind::Video;
    let video_only = matches!(op, ClipOp::Frame { .. } | ClipOp::StripAudio | ClipOp::ExtractAudio)
        || matches!(op, ClipOp::Soundtrack { replace: true, .. });
    ensure!(video || !video_only, "that edit is only for videos");
    let needs_sound = !matches!(
        op,
        ClipOp::Frame { .. }
            | ClipOp::Soundtrack { .. }
            | ClipOp::Cut { .. }
            | ClipOp::Keep { .. }
            | ClipOp::Speed { .. }
            | ClipOp::FadeIn { .. }
            | ClipOp::FadeOut { .. }
            | ClipOp::StripAudio
    );
    ensure!(clip.sound.is_some() || !needs_sound, "this {} has no sound to edit", if video { "video" } else { "item" });
    fn sound(clip: &mut clipedit::Clip) -> Result<&mut clipedit::Sound> {
        clip.sound.as_mut().context("there is no sound to edit")
    }
    match op {
        ClipOp::Cut { start, end } => clipedit::cut(&mut clip, *start, *end, false)?,
        ClipOp::Keep { start, end } => clipedit::cut(&mut clip, *start, *end, true)?,
        ClipOp::Mute { start, end } => clipedit::gain(sound(&mut clip)?, *start, *end, 0.0)?,
        ClipOp::Volume { start, end, decibels } => {
            ensure!(decibels.is_finite() && (-40.0..=20.0).contains(decibels), "volume changes are -40 to 20 dB");
            clipedit::gain(sound(&mut clip)?, *start, *end, 10f32.powf(decibels / 20.0))?
        }
        ClipOp::Speed { factor } => clipedit::speed(&mut clip, *factor)?,
        ClipOp::Frame { at } => return clipedit::still(&clip, *at),
        ClipOp::FadeIn { seconds } => clipedit::fade(&mut clip, *seconds, false)?,
        ClipOp::FadeOut { seconds } => clipedit::fade(&mut clip, *seconds, true)?,
        ClipOp::Normalize => clipedit::normalize(sound(&mut clip)?),
        ClipOp::Denoise => clipedit::denoise(sound(&mut clip)?),
        ClipOp::StripAudio => clip.sound = None,
        ClipOp::ExtractAudio => return clipedit::m4a(sound(&mut clip)?),
        ClipOp::Soundtrack { at, decibels, replace, .. } => {
            clipedit::soundtrack(&mut clip, track.context("choose the sound to lay over")?, *at, *decibels, *replace)?
        }
    }
    if video { clipedit::webm(&clip) } else { clipedit::m4a(clip.sound.as_ref().context("there is no sound left")?) }
}

fn label(op: &ClipOp, title: &str) -> String {
    match op {
        ClipOp::Cut { start, end } => format!("{title} \u{b7} cut {start:.1}-{end:.1}s"),
        ClipOp::Keep { start, end } => format!("{title} \u{b7} {start:.1}-{end:.1}s"),
        ClipOp::Mute { start, end } => format!("{title} \u{b7} muted {start:.1}-{end:.1}s"),
        ClipOp::Volume { start, end, decibels } => format!("{title} \u{b7} {decibels:+.0} dB {start:.1}-{end:.1}s"),
        ClipOp::Speed { factor } => format!("{title} \u{b7} {factor}x"),
        ClipOp::Frame { at } => format!("{title} \u{b7} frame {at:.1}s"),
        ClipOp::FadeIn { .. } => format!("{title} \u{b7} fade in"),
        ClipOp::FadeOut { .. } => format!("{title} \u{b7} fade out"),
        ClipOp::Normalize => format!("{title} \u{b7} even loudness"),
        ClipOp::Denoise => format!("{title} \u{b7} less noise"),
        ClipOp::StripAudio => format!("{title} \u{b7} no sound"),
        ClipOp::ExtractAudio => format!("{title} \u{b7} sound"),
        ClipOp::Soundtrack { replace, .. } => {
            format!("{title} \u{b7} {}", if *replace { "new sound" } else { "mixed" })
        }
    }
}

/// Edits a video or sound on this computer with Cascade's own media framework; the original stays.
pub fn edit_clip(workspace: &Path, session: &str, id: &str, op: &ClipOp) -> Result<Item> {
    let item = find(workspace, session, id)?;
    ensure!(item.kind != Kind::Image, "that item is a picture");
    let input = file_of(workspace, session, &item);
    let track = match op {
        ClipOp::Soundtrack { track, .. } => {
            let other = find(workspace, session, track)?;
            ensure!(other.kind != Kind::Image, "the added sound must be a sound or a video with sound");
            let path = file_of(workspace, session, &other);
            let data = std::fs::read(&path)?;
            Some(
                clipedit::read_sound(&data, Some(other.extension.as_str()))
                    .with_context(|| format!("\"{}\" has no sound", other.title))?,
            )
        }
        _ => None,
    };
    let needs_pictures = item.kind == Kind::Video && !matches!(op, ClipOp::ExtractAudio);
    let clip = clipedit::read(&input, needs_pictures)?;
    let (made, extension) = output_of(op, item.kind);
    let bytes = apply(op, item.kind, clip, track.as_ref())?;
    let name = label(op, &item.title);
    if made == Kind::Image {
        add_image(workspace, session, &name, "", &bytes, Some(id))
    } else {
        add_clip_bytes_from(workspace, session, &bytes, extension, &name, Some(id))
    }
}

pub async fn voice_memo(workspace: &Path, session: &str, text: &str, title: &str) -> Result<Item> {
    ensure!(!text.trim().is_empty() && text.chars().count() <= 6000, "a voice memo holds 1 to 6000 characters");
    let pieces = crate::voice::speak(workspace, text).await?;
    ensure!(!pieces.is_empty(), "the voice engine returned nothing");
    let waves: Option<Vec<crate::media::Audio>> = pieces.iter().map(|p| crate::media::read_wav(&p.data).ok()).collect();
    let (bytes, extension) = match waves {
        Some(waves) if waves.windows(2).all(|w| w[0].rate == w[1].rate && w[0].channels == w[1].channels) => {
            let mut joined = waves[0].clone();
            for wave in &waves[1..] {
                joined.samples.extend_from_slice(&wave.samples);
            }
            (crate::media::write_wav(&joined), "wav")
        }
        _ => {
            let first = sound_extension(&pieces[0].data)?;
            ensure!(
                pieces.iter().all(|p| sound_extension(&p.data).ok() == Some(first)),
                "the voice engine mixed audio formats"
            );
            (pieces.iter().flat_map(|p| p.data.iter().copied()).collect(), first)
        }
    };
    add_clip_bytes(
        workspace,
        session,
        &bytes,
        extension,
        if title.trim().is_empty() { "Voice memo" } else { title },
        text,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_cover_the_selection_and_clip_edits_run_natively() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(10, 10, image::Rgba([200, 10, 10, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let (_, mask) = mask(&png, Region { x: 0.2, y: 0.2, w: 0.3, h: 0.3 }).unwrap();
        let m = image::load_from_memory(&mask).unwrap().to_rgba8();
        assert_eq!(m.get_pixel(3, 3)[3], 0);
        assert_eq!(m.get_pixel(8, 8)[3], 255);
        assert!(mask_rejects());
        let tone = clipedit::Sound {
            samples: (0..48_000).map(|i| (i as f32 * 0.05).sin() * 0.3).collect(),
            rate: 48_000,
            channels: 1,
        };
        let clip = || clipedit::Clip { sound: Some(tone.clone()), ..Default::default() };
        assert!(apply(&ClipOp::Speed { factor: 5.0 }, Kind::Audio, clip(), None).is_err());
        assert!(apply(&ClipOp::Frame { at: 0.5 }, Kind::Audio, clip(), None).is_err());
        assert!(apply(&ClipOp::Denoise, Kind::Audio, clipedit::Clip::default(), None).is_err());
        let kept = apply(&ClipOp::Keep { start: 0.25, end: 0.75 }, Kind::Audio, clip(), None).unwrap();
        let back = clipedit::read_sound(&kept, Some("m4a")).unwrap();
        assert!((back.seconds() - 0.5).abs() < 0.05, "kept {} seconds", back.seconds());
    }

    fn mask_rejects() -> bool {
        mask(b"not a picture", Region { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }).is_err()
    }
}
