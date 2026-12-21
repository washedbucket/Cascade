//! Pictures and videos made on this computer with Cascade's native engine (SD 1.x/2.x/XL, SD3/3.5, FLUX.1, Wan),
//! saved to a chat's media like the ones a provider makes. Videos are written as H.264 MP4.

use cascade_cli::gallery::{self, Item};
use cascade_cli::imagegen::{self, Files, Options, catalog};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

fn text(error: anyhow::Error) -> String {
    format!("{error:#}")
}

static JOBS: Mutex<Option<HashMap<String, Arc<AtomicBool>>>> = Mutex::new(None);

#[tauri::command(async, rename_all = "snake_case")]
pub fn image_models() -> Result<Vec<catalog::PictureModel>, String> {
    let workspace = crate::turns::workspace().map_err(text)?;
    Ok(catalog::models(&cascade_cli::model::folders::files(&workspace)))
}

#[derive(Debug, Deserialize)]
pub struct ImageJob {
    pub id: String,
    pub session_id: String,
    pub files: Files,
    pub options: Options,
    /// A picture in this chat's media to start from (picture-to-picture, inpainting).
    #[serde(default)]
    pub source: Option<String>,
    /// The area to repaint, as fractions of the picture: x, y, width, height.
    #[serde(default)]
    pub region: Option<[f32; 4]>,
    /// Videos: a picture in this chat's media to end on.
    #[serde(default)]
    pub last: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct Progress {
    id: String,
    stage: String,
    done: usize,
    total: usize,
}

pub struct Watcher {
    pub app: AppHandle,
    pub id: String,
    pub stop: Arc<AtomicBool>,
}

/// Registers a job so `image_cancel` can stop it.
pub fn track(id: &str, stop: Arc<AtomicBool>) {
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(id.to_string(), stop);
}

pub fn untrack(id: &str) {
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).remove(id);
}

impl imagegen::Watch for Watcher {
    fn stage(&self, what: &str) {
        let _ = self
            .app
            .emit("cascade://imagegen", Progress { id: self.id.clone(), stage: what.to_string(), done: 0, total: 0 });
    }
    fn step(&self, done: usize, total: usize) {
        let _ = self
            .app
            .emit("cascade://imagegen", Progress { id: self.id.clone(), stage: "Generating".into(), done, total });
    }
    fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn image_generate(app: AppHandle, job: ImageJob) -> Result<Item, String> {
    let workspace = crate::turns::workspace().map_err(text)?;
    let stop = Arc::new(AtomicBool::new(false));
    JOBS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(job.id.clone(), stop.clone());
    let id = job.id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Item> {
        let mut options = job.options;
        if options.seed == 0 {
            options.seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1)
                % 4_294_967_291
                + 1;
        }
        if let Some(source) = &job.source {
            let bytes = gallery::image(&workspace, &job.session_id, source)?;
            if options.width == 0 || options.height == 0 {
                (options.width, options.height) = imagegen::picture_size(&bytes)?;
            }
            if let Some(r) = job.region {
                options.mask = Some(imagegen::region_mask(options.width, options.height, r)?);
            }
            options.init = Some(bytes);
        }
        let watcher = Watcher { app, id: job.id.clone(), stop };
        let (png, report) = imagegen::generate(&job.files, &options, &watcher)?;
        let title: String = options.prompt.chars().take(60).collect();
        let note = format!(
            "{} · {} steps · seed {} · {:.0} s",
            report.family.label(),
            report.steps,
            report.seed,
            report.seconds
        );
        gallery::add_image(
            &workspace,
            &job.session_id,
            &title,
            &format!("{}\n\n{note}", options.prompt),
            &png,
            job.source.as_deref(),
        )
    })
    .await;
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).remove(&id);
    result.map_err(|e| e.to_string())?.map_err(text)
}

/// RGB frames to an H.264 MP4 (every frame a key frame), BT.709 limited range.
fn mp4(video: &imagegen::Video) -> anyhow::Result<Vec<u8>> {
    use rust_media_framework::{h264enc, mp4};
    let (w, h) = (video.width, video.height);
    anyhow::ensure!(w >= 16 && h >= 16 && w % 2 == 0 && h % 2 == 0, "the video size {w}x{h} cannot be encoded");
    let (mb_w, mb_h) = (w.div_ceil(16) as u32, h.div_ceil(16) as u32);
    let (pw, ph) = (mb_w as usize * 16, mb_h as usize * 16);
    let mut sps = vec![0x67];
    sps.extend(h264enc::escape_rbsp(&h264enc::encode_sps_bt709(mb_w, mb_h, (pw - w) as u32 / 2, (ph - h) as u32 / 2)));
    let mut pps = vec![0x68];
    pps.extend(h264enc::escape_rbsp(&h264enc::encode_pps()));
    let mut avcc = vec![1, sps[1], sps[2], sps[3], 0xFF, 0xE1];
    avcc.extend((sps.len() as u16).to_be_bytes());
    avcc.extend(&sps);
    avcc.push(1);
    avcc.extend((pps.len() as u16).to_be_bytes());
    avcc.extend(&pps);
    let mut writer = mp4::Writer::new(std::io::Cursor::new(Vec::new()))?;
    let track = writer.add_track(mp4::TrackSetup::H264 { width: w as u32, height: h as u32, avcc }, 90_000);
    let mut encoder = h264enc::IntraEncoder::new(mb_w, mb_h, 23);
    let duration = 90_000 / video.fps.max(1);
    for frame in &video.frames {
        let px = |x: usize, y: usize| {
            let i = (y.min(h - 1) * w + x.min(w - 1)) * 3;
            (frame[i] as f32, frame[i + 1] as f32, frame[i + 2] as f32)
        };
        let mut luma = vec![0u8; pw * ph];
        let (mut u, mut v) = (vec![0u8; pw * ph / 4], vec![0u8; pw * ph / 4]);
        for y in 0..ph {
            for x in 0..pw {
                let (r, g, b) = px(x, y);
                luma[y * pw + x] = (16.0 + 0.1826 * r + 0.6142 * g + 0.0620 * b + 0.5) as u8;
            }
        }
        for cy in 0..ph / 2 {
            for cx in 0..pw / 2 {
                let mut sum = (0.0, 0.0, 0.0);
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (r, g, b) = px(cx * 2 + dx, cy * 2 + dy);
                    sum = (sum.0 + r / 4.0, sum.1 + g / 4.0, sum.2 + b / 4.0);
                }
                let (r, g, b) = sum;
                u[cy * pw / 2 + cx] = (128.0 - 0.1006 * r - 0.3386 * g + 0.4392 * b + 0.5).clamp(0.0, 255.0) as u8;
                v[cy * pw / 2 + cx] = (128.0 + 0.4392 * r - 0.3989 * g - 0.0403 * b + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
        let nal = encoder.encode_idr(&luma, &u, &v, pw as u32, ph as u32)?;
        let body = &nal[4..];
        let mut sample = (body.len() as u32).to_be_bytes().to_vec();
        sample.extend_from_slice(body);
        writer.write_sample(track, &sample, duration, 0, true)?;
    }
    Ok(writer.finish()?.into_inner())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn video_generate(app: AppHandle, job: ImageJob) -> Result<Item, String> {
    let workspace = crate::turns::workspace().map_err(text)?;
    let stop = Arc::new(AtomicBool::new(false));
    JOBS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(job.id.clone(), stop.clone());
    let id = job.id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Item> {
        let mut options = job.options;
        if options.seed == 0 {
            options.seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1)
                % 4_294_967_291
                + 1;
        }
        if let Some(first) = &job.source {
            options.init = Some(gallery::image(&workspace, &job.session_id, first)?);
        }
        if let Some(last) = &job.last {
            options.last = Some(gallery::image(&workspace, &job.session_id, last)?);
        }
        let watcher = Watcher { app, id: job.id.clone(), stop };
        let (video, report) = imagegen::generate_video(&job.files, &options, &watcher)?;
        let bytes = mp4(&video)?;
        let title: String = options.prompt.chars().take(60).collect();
        let note = format!(
            "{} · {} frames · {} steps · seed {} · {:.0} s",
            report.family.label(),
            video.frames.len(),
            report.steps,
            report.seed,
            report.seconds
        );
        // LTX-2 also makes the soundtrack; it is kept beside the video as a WAV with the same title.
        if let Some(sound) = &video.audio {
            let wav = match sound.channels.as_slice() {
                [left, right, ..] => cascade_cli::audiogen::nn::wav_stereo(left, right, sound.rate),
                [mono] => cascade_cli::audiogen::nn::wav(mono, sound.rate),
                [] => Vec::new(),
            };
            if !wav.is_empty() {
                gallery::add_clip_bytes(
                    &workspace,
                    &job.session_id,
                    &wav,
                    "wav",
                    &format!("{title} (sound)"),
                    &format!("{}\n\n{note}", options.prompt),
                )?;
            }
        }
        gallery::add_clip_bytes(
            &workspace,
            &job.session_id,
            &bytes,
            "mp4",
            &title,
            &format!("{}\n\n{note}", options.prompt),
        )
    })
    .await;
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).remove(&id);
    result.map_err(|e| e.to_string())?.map_err(text)
}

#[tauri::command(rename_all = "snake_case")]
pub fn image_cancel(id: String) {
    if let Some(stop) = JOBS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).get(&id) {
        stop.store(true, Ordering::Relaxed);
    }
}

/// The ready-made looks (camera moves, effects, styles) the Studio offers.
#[tauri::command]
pub fn generation_presets() -> Vec<imagegen::presets::Preset> {
    imagegen::presets::PRESETS.to_vec()
}

#[derive(Debug, Deserialize)]
pub struct StoryJob {
    #[serde(flatten)]
    pub job: ImageJob,
    /// Looks every shot shares.
    #[serde(default)]
    pub style: Vec<String>,
    pub shots: Vec<imagegen::presets::Shot>,
}

/// Several shots made in turn, each starting on the last frame of the one before, saved as one video.
#[tauri::command(rename_all = "snake_case")]
pub async fn video_story(app: AppHandle, story: StoryJob) -> Result<Item, String> {
    let workspace = crate::turns::workspace().map_err(text)?;
    let stop = Arc::new(AtomicBool::new(false));
    track(&story.job.id, stop.clone());
    let id = story.job.id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Item> {
        let StoryJob { job, style, shots } = story;
        let mut options = job.options;
        if options.seed == 0 {
            options.seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1)
                % 4_294_967_291
                + 1;
        }
        if let Some(first) = &job.source {
            options.init = Some(gallery::image(&workspace, &job.session_id, first)?);
        }
        let watcher = Watcher { app, id: job.id.clone(), stop };
        let (video, reports) = imagegen::presets::story(&job.files, &options, &style, &shots, &watcher)?;
        let bytes = mp4(&video)?;
        let title: String =
            shots.iter().map(|s| s.prompt.as_str()).next().unwrap_or("Story").chars().take(60).collect();
        let seconds: f32 = reports.iter().map(|r| r.seconds).sum();
        let words =
            shots.iter().enumerate().map(|(i, s)| format!("{}. {}", i + 1, s.prompt)).collect::<Vec<_>>().join("\n");
        let note =
            format!("{} shots · {} frames · seed {} · {seconds:.0} s", shots.len(), video.frames.len(), options.seed);
        gallery::add_clip_bytes(
            &workspace,
            &job.session_id,
            &bytes,
            "mp4",
            &title,
            &format!("{}\n{words}\n\n{note}", options.prompt),
        )
    })
    .await;
    untrack(&id);
    result.map_err(|e| e.to_string())?.map_err(text)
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
        .command("image_models", |_args, _app| host::reply(image_models()))
        .command("image_cancel", |args, _app| {
            image_cancel(host::arg::<String>(&args, "id")?);
            Ok(serde_json::Value::Null)
        })
        .command("generation_presets", |_args, _app| host::json(generation_presets()))
}
