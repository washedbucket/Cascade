//! Speech, cloned voices and music made on this computer with Cascade's native audio engine, saved to a chat's media.

use crate::images::Watcher;
use cascade_cli::audiogen::{self, demucs, musicgen, nn, orpheus, snac};
use cascade_cli::gallery::{self, Item};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use tauri::AppHandle;

fn text(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn audio_models() -> Result<Vec<audiogen::AudioModel>, String> {
    let workspace = crate::turns::workspace().map_err(text)?;
    Ok(audiogen::models(&cascade_cli::model::folders::files(&workspace)))
}

#[derive(Debug, Deserialize)]
pub struct AudioJob {
    pub id: String,
    pub session_id: String,
    /// "speech", "clone" or "music".
    pub kind: String,
    pub model: PathBuf,
    #[serde(default)]
    pub codec: Option<PathBuf>,
    pub text: String,
    #[serde(default)]
    pub voice: String,
    /// A WAV clip in this chat's media to clone, and what it says.
    #[serde(default)]
    pub reference: Option<String>,
    #[serde(default)]
    pub transcript: String,
    #[serde(default = "ten")]
    pub seconds: f32,
    #[serde(default = "three")]
    pub cfg: f32,
    #[serde(default)]
    pub seed: u64,
}

fn ten() -> f32 {
    10.0
}

fn three() -> f32 {
    3.0
}

#[tauri::command(rename_all = "snake_case")]
pub async fn audio_generate(app: AppHandle, job: AudioJob) -> Result<Vec<Item>, String> {
    let workspace = crate::turns::workspace().map_err(text)?;
    let stop = Arc::new(AtomicBool::new(false));
    crate::images::track(&job.id, stop.clone());
    let id = job.id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Vec<Item>> {
        if job.kind == "stems" {
            let item = job.reference.as_deref().ok_or_else(|| anyhow::anyhow!("pick a song to split"))?;
            let path = gallery::clip_path(&workspace, &job.session_id, item)?;
            let (channels, from) =
                nn::read_wav_channels(&std::fs::read(&path)?).map_err(|e| e.context("splitting reads WAV files"))?;
            let left = nn::resample(&channels[0], from, demucs::RATE);
            let right = if channels.len() > 1 { nn::resample(&channels[1], from, demucs::RATE) } else { left.clone() };
            let watcher = Watcher { app, id: job.id.clone(), stop };
            let net = demucs::HtDemucs::load(&job.model)?;
            cascade_cli::imagegen::Watch::stage(&watcher, "Splitting the song");
            let stems = net.separate(&left, &right, &watcher)?;
            let song = std::path::Path::new(&path).file_stem().and_then(|s| s.to_str()).unwrap_or("song").to_string();
            return net
                .sources
                .iter()
                .zip(stems)
                .map(|(name, [l, r])| {
                    gallery::add_clip_bytes(
                        &workspace,
                        &job.session_id,
                        &nn::wav_stereo(&l, &r, demucs::RATE),
                        "wav",
                        &format!("{song} · {name}"),
                        &format!("{name} from {song} (Hybrid Transformer Demucs)"),
                    )
                })
                .collect();
        }
        let seed = if job.seed == 0 {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
                | 1
        } else {
            job.seed
        };
        let watcher = Watcher { app, id: job.id.clone(), stop };
        let (samples, rate, note) = if job.kind == "music" {
            let (samples, rate) = musicgen::compose(
                &job.model,
                &job.text,
                job.seconds,
                job.cfg,
                1.0,
                seed,
                None,
                cascade_cli::imagegen::vocab::load,
                &watcher,
            )?;
            (samples, rate, format!("MusicGen · {:.0} s · seed {seed}", job.seconds))
        } else {
            let codec = snac::Snac::load(
                job.codec
                    .as_deref()
                    .ok_or_else(|| anyhow::anyhow!("the SNAC codec is missing; download it with the voice pack"))?,
            )?;
            let clip = match &job.reference {
                Some(item) => {
                    let path = gallery::clip_path(&workspace, &job.session_id, item)?;
                    let (samples, from) =
                        nn::read_wav(&std::fs::read(&path)?).map_err(|e| e.context("voice cloning reads WAV clips"))?;
                    Some(nn::resample(&samples, from, codec.rate))
                }
                None => None,
            };
            let request = orpheus::Request {
                text: &job.text,
                voice: if clip.is_some() { "" } else { &job.voice },
                reference: clip.as_deref().map(|c| (c, job.transcript.as_str())),
                temperature: 0.6,
                seed,
            };
            let samples = orpheus::speak(&job.model, &codec, &request, &watcher)?;
            (
                samples,
                codec.rate,
                if clip.is_some() {
                    format!("Orpheus · cloned voice · seed {seed}")
                } else {
                    format!("Orpheus · {} · seed {seed}", job.voice)
                },
            )
        };
        let title: String = job.text.chars().take(60).collect();
        Ok(vec![gallery::add_clip_bytes(
            &workspace,
            &job.session_id,
            &nn::wav(&samples, rate),
            "wav",
            &title,
            &format!("{}\n\n{note}", job.text),
        )?])
    })
    .await;
    crate::images::untrack(&id);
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
    builder.command("audio_models", |_args, _app| host::reply(audio_models()))
}
