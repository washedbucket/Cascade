//! Picture models on this computer: every diffusion model in Cascade's model folder and the folders it reads, with
//! the text encoders and autoencoder each one needs matched from the files around it.

use super::{Family, Files, Part, inspect, store::Store};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

type Key = (PathBuf, u64, Option<SystemTime>);
static PARTS: Mutex<Option<HashMap<Key, Option<Part>>>> = Mutex::new(None);

/// What a file is, remembered by path, size and modification time.
pub fn part(path: &Path) -> Option<Part> {
    let meta = std::fs::metadata(path).ok()?;
    let key = (path.to_path_buf(), meta.len(), meta.modified().ok());
    if let Some(found) = PARTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).get(&key) {
        return *found;
    }
    let found = inspect(path).ok();
    PARTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(key, found);
    found
}

/// Whether a model file belongs to picture making (so chat model lists leave it out).
pub fn is_picture_file(path: &Path) -> bool {
    part(path).is_some()
}

#[derive(Debug, Clone, Serialize)]
pub struct PictureModel {
    pub id: String,
    pub label: String,
    pub family: Family,
    pub bytes: u64,
    pub files: Files,
    /// Parts it still needs ("CLIP-L", "T5-XXL", "autoencoder"…).
    pub missing: Vec<String>,
    /// Video models: whether a first picture is "required" (I2V, FLF2V) or "optional" (TI2V).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<&'static str>,
}

fn label(path: &Path) -> String {
    path.file_stem().and_then(|s| s.to_str()).unwrap_or("model").replace(['_', '-'], " ")
}

/// What a checkpoint carries inside it besides the diffusion model.
fn inside(path: &Path) -> (bool, bool, bool, bool) {
    let Ok(store) = Store::open(&[path]) else { return (false, false, false, false) };
    let any = |p: &[&str]| p.iter().any(|p| store.any_prefix(p));
    (
        any(&["first_stage_model.", "vae."]),
        any(&["cond_stage_model.", "conditioner.embedders.0.", "text_encoders.clip_l."]),
        any(&["conditioner.embedders.1.", "text_encoders.clip_g.", "cond_stage_model.model."]),
        any(&["text_encoders.t5xxl."]),
    )
}

fn nearest(model: &Path, candidates: &[(PathBuf, Part)], want: impl Fn(&Part) -> bool) -> Option<PathBuf> {
    let dir = model.parent();
    let score = |p: &Path| -> usize {
        let mut s = 0;
        let mut a = dir;
        while let Some(d) = a {
            if p.starts_with(d) {
                return s;
            }
            s += 1;
            a = d.parent();
        }
        usize::MAX
    };
    candidates.iter().filter(|(_, part)| want(part)).min_by_key(|(p, _)| score(p)).map(|(p, _)| p.clone())
}

/// Picture models among `files` (any model files found on disk), each with its parts matched.
pub fn models(files: &[PathBuf]) -> Vec<PictureModel> {
    let parts: Vec<(PathBuf, Part)> = files.iter().filter_map(|p| part(p).map(|x| (p.clone(), x))).collect();
    let mut out = Vec::new();
    for (path, part) in &parts {
        let Part::Model(family) = *part else { continue };
        if family == Family::Ltx2 {
            out.push(ltx2_entry(path, files, &parts));
            continue;
        }
        if family.video() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
            // Wan 2.2 A14B comes as a high-noise and a low-noise model: list the pair once.
            let partner = |from: &str, to: &str| {
                let want = name.replace(from, to);
                parts
                    .iter()
                    .find(|(p, x)| {
                        *x == Part::Model(Family::Wan)
                            && p.parent() == path.parent()
                            && p.file_name().and_then(|n| n.to_str()).map(str::to_lowercase).as_deref()
                                == Some(want.as_str())
                    })
                    .map(|(p, _)| p.clone())
            };
            if name.contains("low_noise") && partner("low_noise", "high_noise").is_some() {
                continue;
            }
            let mut f = Files { model: path.clone(), ..Default::default() };
            if name.contains("high_noise") {
                f.low_noise = partner("high_noise", "low_noise");
            }
            // TI2V 5B reads 48 latent channels (Wan 2.2 autoencoder); I2V models with a picture projection read CLIP.
            let (inputs, clip) = Store::open(&[path])
                .ok()
                .and_then(|st| {
                    let v = ["model.diffusion_model.", "diffusion_model.", ""]
                        .iter()
                        .map(|p| st.view(p))
                        .find(|v| v.has("patch_embedding.weight"))?;
                    Some((v.shape("patch_embedding.weight")?[1], v.has("img_emb.proj.0.weight")))
                })
                .unwrap_or((16, false));
            let channels = if inputs == 48 { 48 } else { 16 };
            f.vae = nearest(path, &parts, |p| *p == Part::VideoVae { channels });
            f.t5 = nearest(path, &parts, |p| *p == Part::Umt5);
            let mut missing = Vec::new();
            if f.vae.is_none() {
                missing.push(if channels == 48 { "Wan 2.2 autoencoder" } else { "Wan autoencoder" }.to_string());
            }
            if clip {
                f.clip_vision = nearest(path, &parts, |p| *p == Part::ClipVision);
                if f.clip_vision.is_none() {
                    missing.push("CLIP vision".to_string());
                }
            }
            if f.t5.is_none() {
                missing.push("umT5-XXL".to_string());
            }
            let picture = match inputs {
                36 => Some("required"),
                48 => Some("optional"),
                _ => None,
            };
            out.push(PictureModel {
                id: path.to_string_lossy().into_owned(),
                label: label(path),
                family,
                bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
                files: f,
                missing,
                picture,
            });
            continue;
        }
        let (has_vae, has_l, has_g, has_t5) = inside(path);
        let mut f = Files { model: path.clone(), ..Default::default() };
        let mut missing = Vec::new();
        let channels = if matches!(family, Family::Sd3 | Family::Flux) { 16 } else { 4 };
        if !has_vae {
            f.vae = nearest(path, &parts, |p| *p == Part::Vae { channels });
            if f.vae.is_none() {
                missing.push("autoencoder".to_string());
            }
        }
        if matches!(family, Family::Sd3 | Family::Flux) && !has_l {
            f.clip_l = nearest(path, &parts, |p| *p == Part::ClipL);
            if f.clip_l.is_none() {
                missing.push("CLIP-L".to_string());
            }
        }
        if family == Family::Sd3 && !has_g {
            f.clip_g = nearest(path, &parts, |p| *p == Part::ClipG);
            if f.clip_g.is_none() {
                missing.push("CLIP-G".to_string());
            }
        }
        if matches!(family, Family::Sd3 | Family::Flux) && !has_t5 {
            f.t5 = nearest(path, &parts, |p| *p == Part::T5);
            if f.t5.is_none() && family == Family::Flux {
                missing.push("T5-XXL".to_string());
            }
        }
        out.push(PictureModel {
            id: path.to_string_lossy().into_owned(),
            label: label(path),
            family,
            bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
            files: f,
            missing,
            picture: None,
        });
    }
    out.sort_by_key(|a| a.label.to_lowercase());
    out
}

/// LTX-2: the transformer file may carry the autoencoders and connectors (the official single files) or come with
/// them as side files (the GGUF conversions); Gemma 3 12B reads the prompt.
fn ltx2_entry(path: &Path, all: &[PathBuf], parts: &[(PathBuf, Part)]) -> PictureModel {
    let mut f = Files { model: path.to_path_buf(), ..Default::default() };
    let (has_vae, has_audio, has_connectors) = Store::open(&[path])
        .map(|s| {
            (
                s.any_prefix("vae.decoder."),
                s.any_prefix("audio_vae.decoder."),
                s.any_prefix("text_embedding_projection."),
            )
        })
        .unwrap_or((false, false, false));
    let mut missing = Vec::new();
    if !has_vae {
        f.vae = nearest(path, parts, |p| *p == Part::LtxVideoVae);
        if f.vae.is_none() {
            missing.push("LTX-2 video autoencoder".to_string());
        }
    }
    if !has_audio {
        f.audio_vae = nearest(path, parts, |p| *p == Part::LtxAudio);
        if f.audio_vae.is_none() {
            missing.push("LTX-2 audio autoencoder".to_string());
        }
    }
    if !has_connectors {
        f.connectors = nearest(path, parts, |p| *p == Part::LtxConnectors);
        if f.connectors.is_none() {
            missing.push("LTX-2 embeddings connectors".to_string());
        }
    }
    let gemma: Vec<(PathBuf, Part)> = all
        .iter()
        .filter(|p| {
            let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase().replace(['_', '.'], "-");
            (n.contains("gemma-3-12b") || n.contains("gemma3-12b")) && !n.contains("mmproj")
        })
        .map(|p| (p.clone(), Part::ClipL))
        .collect();
    f.text_encoder = nearest(path, &gemma, |_| true);
    if f.text_encoder.is_none() {
        missing.push("Gemma 3 12B".to_string());
    }
    PictureModel {
        id: path.to_string_lossy().into_owned(),
        label: label(path),
        family: Family::Ltx2,
        bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        files: f,
        missing,
        picture: None,
    }
}
