//! Pictures from text on this computer, written natively for Cascade's engine.
//!
//! Stable Diffusion 1.x and 2.x, SDXL (base, Turbo, Lightning, fine-tunes) and their inpainting models: one
//!   checkpoint with its own text encoders and autoencoder.
//! Stable Diffusion 3 and 3.5: the MMDiT plus CLIP-L, CLIP-G, T5-XXL (optional) and the 16-channel autoencoder.
//! FLUX.1 dev, schnell and fine-tunes: the transformer plus CLIP-L, T5-XXL and the FLUX autoencoder.
//! Video: Wan 2.1 (1.3B, 14B) and Wan 2.2 A14B text to video, with umT5-XXL and the Wan 2.1 autoencoder.
//! Video with sound: LTX-2 and LTX-2.3 (dev and distilled), reading the prompt with Gemma 3 through the engine.
//!
//! Files may be safetensors (F32, F16, BF16, FP8) or GGUF (any engine quantization). Pictures can be made from
//! scratch, from another picture (`strength`), or only inside a mask (inpainting). Sampling: Euler, Euler
//! ancestral and DPM++ 2M on the discrete SD schedule (normal or Karras), Euler on the rectified-flow schedule.

pub use inference_diffusion::{clip, encode_png, esrgan, flux, ltx2, ltx2_vae, mmdit, taesd, unet, vae, wan, zimage};
pub use inference_ops::{Noise, Silent, Watch, ops, store, t5};
pub mod catalog;
mod ltx2_job;
pub mod presets;
pub mod vocab;

use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Subcommand};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use store::{Store, View};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Sd1,
    Sd2,
    Sdxl,
    Sd3,
    Flux,
    Wan,
    Ltx2,
    ZImage,
}

impl Family {
    pub fn label(self) -> &'static str {
        match self {
            Family::Sd1 => "Stable Diffusion 1.x",
            Family::Sd2 => "Stable Diffusion 2.x",
            Family::Sdxl => "SDXL",
            Family::Sd3 => "Stable Diffusion 3",
            Family::Flux => "FLUX.1",
            Family::Wan => "Wan video",
            Family::Ltx2 => "LTX-2 video",
            Family::ZImage => "Z-Image",
        }
    }

    fn flow(self) -> bool {
        matches!(self, Family::Sd3 | Family::Flux | Family::Wan | Family::Ltx2 | Family::ZImage)
    }

    /// Whether the family makes videos instead of pictures.
    pub fn video(self) -> bool {
        matches!(self, Family::Wan | Family::Ltx2)
    }

    fn latent_scale(self) -> (f32, f32) {
        match self {
            Family::Sd1 | Family::Sd2 => (0.18215, 0.0),
            Family::Sdxl => (0.13025, 0.0),
            Family::Sd3 => (1.5305, 0.0609),
            Family::Flux | Family::ZImage => (0.3611, 0.1159),
            Family::Wan | Family::Ltx2 => (1.0, 0.0),
        }
    }
}

/// What a weights file holds, read from its tensor names only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// A diffusion model, possibly with text encoders and autoencoder inside.
    Model(Family),
    ClipL,
    ClipG,
    T5,
    /// The multilingual umT5-XXL encoder (Wan).
    Umt5,
    Vae {
        channels: usize,
    },
    /// A causal 3-D autoencoder of Wan (16 latent channels for 2.1, 48 for 2.2).
    VideoVae {
        channels: usize,
    },
    /// A CLIP vision tower (Wan 2.1 I2V).
    ClipVision,
    /// LTX-2's video autoencoder.
    LtxVideoVae,
    /// LTX-2's audio autoencoder with its vocoder.
    LtxAudio,
    /// LTX-2's prompt projection and connectors.
    LtxConnectors,
}

const MODEL_PREFIXES: [&str; 3] = ["model.diffusion_model.", "diffusion_model.", ""];
const VAE_PREFIXES: [&str; 3] = ["first_stage_model.", "vae.", ""];

fn find<'a>(stores: &'a [Store], prefixes: &[&str], test: impl Fn(&View<'a>) -> bool) -> Option<View<'a>> {
    stores.iter().find_map(|s| prefixes.iter().map(|p| s.view(p)).find(|v| test(v)))
}

/// The loaded files of one picture model, each component looked up in its own file first, then in the checkpoint.
struct Bundle {
    main: Store,
    vae: Option<Store>,
    clip_l: Option<Store>,
    clip_g: Option<Store>,
    t5: Option<Store>,
}

impl Bundle {
    fn open(files: &Files) -> Result<Self> {
        let open = |p: &Option<PathBuf>| p.as_deref().map(|p| Store::open(&[p])).transpose();
        Ok(Self {
            main: open_main(files)?,
            vae: open(&files.vae)?,
            clip_l: open(&files.clip_l)?,
            clip_g: open(&files.clip_g)?,
            t5: open(&files.t5)?,
        })
    }

    fn pick<'a>(
        &'a self,
        own: &'a Option<Store>,
        own_prefixes: &[&str],
        main_prefixes: &[&str],
        test: impl Fn(&View<'a>) -> bool,
    ) -> Option<View<'a>> {
        own.as_ref()
            .and_then(|s| find(std::slice::from_ref(s), own_prefixes, &test))
            .or_else(|| find(std::slice::from_ref(&self.main), main_prefixes, &test))
    }

    fn clip_l(&self) -> Option<View<'_>> {
        self.pick(
            &self.clip_l,
            &["", "text_encoders.clip_l.transformer."],
            &[
                "cond_stage_model.transformer.",
                "conditioner.embedders.0.transformer.",
                "text_encoders.clip_l.transformer.",
            ],
            clip::present,
        )
    }

    fn clip_g(&self) -> Option<View<'_>> {
        self.pick(
            &self.clip_g,
            &["", "text_encoders.clip_g.transformer."],
            &["conditioner.embedders.1.model.", "text_encoders.clip_g.transformer.", "cond_stage_model.model."],
            clip::present,
        )
    }

    fn t5(&self) -> Option<View<'_>> {
        self.pick(
            &self.t5,
            &["", "text_encoders.t5xxl.transformer."],
            &["text_encoders.t5xxl.transformer."],
            t5::present,
        )
    }

    fn vae(&self, channels: usize) -> Option<View<'_>> {
        let fits = |v: &View<'_>| vae::present(v) && vae::latent_channels(v) == Some(channels);
        self.pick(&self.vae, &["", "first_stage_model.", "vae."], &["first_stage_model.", "vae."], fits)
    }
}

fn family_of(v: &View<'_>) -> Option<Family> {
    if ltx2::present(v) {
        return Some(Family::Ltx2);
    }
    if wan::present(v) {
        return Some(Family::Wan);
    }
    if zimage::present(v) {
        return Some(Family::ZImage);
    }
    if flux::present(v) {
        return Some(Family::Flux);
    }
    if mmdit::present(v) {
        return Some(Family::Sd3);
    }
    if unet::Unet::present(v) {
        let context = (0..v.count("input_blocks."))
            .find_map(|i| v.shape(&format!("input_blocks.{i}.1.transformer_blocks.0.attn2.to_k.weight")).map(|s| s[1]))
            .unwrap_or(768);
        return Some(if v.has("label_emb.0.0.weight") {
            Family::Sdxl
        } else if context == 1024 {
            Family::Sd2
        } else {
            Family::Sd1
        });
    }
    None
}

/// Classifies a weights file without loading it.
pub fn inspect(path: &Path) -> Result<Part> {
    let store = Store::open(&[path])?;
    let stores = [store];
    if let Some(v) = find(&stores, &MODEL_PREFIXES, |v| family_of(v).is_some()) {
        return Ok(Part::Model(family_of(&v).unwrap()));
    }
    let s = &stores[0];
    let root = s.view("");
    if t5::present(&root) {
        let vocabulary = ["shared.weight", "encoder.embed_tokens.weight", "token_embd.weight"]
            .iter()
            .find_map(|n| root.shape(n))
            .map_or(0, |s| s[0].max(*s.last().unwrap()));
        return Ok(if vocabulary > 100_000 { Part::Umt5 } else { Part::T5 });
    }
    if find(&stores, &["", "vae."], ltx2_vae::video_decoder_present).is_some() {
        return Ok(Part::LtxVideoVae);
    }
    if find(&stores, &["audio_vae."], ltx2_vae::audio_decoder_present).is_some() {
        return Ok(Part::LtxAudio);
    }
    if find(&stores, &["", "model.diffusion_model."], |v| {
        v.has("text_embedding_projection.aggregate_embed.weight")
            || v.has("text_embedding_projection.video_aggregate_embed.weight")
    })
    .is_some()
    {
        return Ok(Part::LtxConnectors);
    }
    if let Some(v) = find(&stores, &["", "vae."], wan::decoder_present) {
        return Ok(Part::VideoVae { channels: v.shape("conv2.weight").map_or(16, |s| s[0]) });
    }
    if clip::vision_present(&root) && !clip::present(&root) {
        return Ok(Part::ClipVision);
    }
    if clip::present(&root) {
        return Ok(if clip::width(&root) >= 1280 { Part::ClipG } else { Part::ClipL });
    }
    if let Some(v) = find(&stores, &VAE_PREFIXES, vae::present) {
        return Ok(Part::Vae { channels: vae::latent_channels(&v).unwrap_or(4) });
    }
    bail!("{} is not a picture model Cascade knows", path.display())
}

/// Every file a picture needs. Only `model` is required for SD 1.x/2.x/XL single-file checkpoints.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Files {
    pub model: PathBuf,
    #[serde(default)]
    pub vae: Option<PathBuf>,
    #[serde(default)]
    pub clip_l: Option<PathBuf>,
    #[serde(default)]
    pub clip_g: Option<PathBuf>,
    #[serde(default)]
    pub t5: Option<PathBuf>,
    /// Wan 2.2 A14B's second model, used for the last, low-noise steps.
    #[serde(default)]
    pub low_noise: Option<PathBuf>,
    /// CLIP ViT-H/14 vision tower for Wan 2.1 I2V and FLF2V.
    #[serde(default)]
    pub clip_vision: Option<PathBuf>,
    /// LTX-2: Gemma 3 12B (any engine format), which reads the prompt.
    #[serde(default)]
    pub text_encoder: Option<PathBuf>,
    /// LTX-2: the audio autoencoder and vocoder, when not inside the model file.
    #[serde(default)]
    pub audio_vae: Option<PathBuf>,
    /// LTX-2: the prompt projection and connectors, when not inside the model file.
    #[serde(default)]
    pub connectors: Option<PathBuf>,
    /// A TAESD decoder (taesd, taesdxl, taesd3 or taef1): much faster drawing than the full autoencoder.
    #[serde(default)]
    pub taesd: Option<PathBuf>,
    /// LoRAs merged into the picture or video model, each with its strength.
    #[serde(default)]
    pub loras: Vec<(PathBuf, f32)>,
}

/// Opens the main model and merges the requested LoRAs into it.
fn open_main(files: &Files) -> Result<Store> {
    let mut main = Store::open(&[&files.model])?;
    for (path, strength) in &files.loras {
        let (merged, total) = main.apply_lora(path, *strength)?;
        ensure!(
            merged > 0,
            "none of the {total} layers in {} match this model (the LoRA may use another layer naming)",
            path.display()
        );
        eprintln!("merged {merged} of {total} LoRA layers from {}", path.display());
    }
    Ok(main)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Sampler {
    Euler,
    EulerA,
    DpmPp2m,
    /// Heun's second-order method (two model calls per step).
    #[doc = " Heun's second-order method (two model calls per step)."]
    Heun,
    /// DPM-Solver-2: a midpoint step in log-sigma.
    #[doc = " DPM-Solver-2: a midpoint step in log-sigma."]
    Dpm2,
    /// DPM++ 2S ancestral: a midpoint step with fresh noise after it.
    #[doc = " DPM++ 2S ancestral: a midpoint step with fresh noise after it."]
    DpmPp2sA,
    /// Latent consistency models: each step jumps to the prediction and re-noises it.
    #[doc = " Latent consistency models: each step jumps to the prediction and re-noises it."]
    Lcm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Schedule {
    /// Evenly spaced timesteps from the last to the first.
    #[doc = " Evenly spaced timesteps from the last to the first."]
    Normal,
    /// Karras et al. noise levels.
    #[doc = " Karras et al. noise levels."]
    Karras,
    /// Ends exactly on the last timestep (Turbo and Lightning models).
    #[doc = " Ends exactly on the last timestep (Turbo and Lightning models)."]
    Trailing,
    /// Diffusers' default for SD: evenly spaced from step 1.
    #[doc = " Diffusers' default for SD: evenly spaced from step 1."]
    Leading,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub prompt: String,
    pub negative: String,
    pub width: usize,
    pub height: usize,
    pub steps: usize,
    /// Classifier-free guidance; 1 turns it off (one model pass per step).
    pub cfg: f32,
    /// FLUX dev's built-in guidance.
    pub guidance: f32,
    pub sampler: Sampler,
    pub schedule: Schedule,
    pub seed: u64,
    /// Starting picture (PNG/JPEG bytes) for picture-to-picture and inpainting.
    #[serde(skip)]
    pub init: Option<Vec<u8>>,
    /// The picture a video ends on (Wan 2.1 FLF2V, Wan 2.2 I2V A14B).
    #[serde(skip)]
    pub last: Option<Vec<u8>>,
    /// White where the picture may change (any size; resized), for inpainting.
    #[serde(skip)]
    pub mask: Option<Vec<u8>>,
    /// How much of the starting picture to repaint, 0..1.
    pub strength: f32,
    /// SD 2.x 768 models predict velocity; `None` guesses from the file name.
    pub v_prediction: Option<bool>,
    /// Text-encoder layers to skip at the end (SD 1.x "clip skip"), 0 for the model's own choice.
    pub clip_skip: usize,
    /// Rectified-flow shift (SD3); FLUX dev uses a resolution-dependent shift instead.
    pub shift: Option<f32>,
    /// Video length in frames (Wan rounds it to 4n + 1).
    pub frames: usize,
    /// Video frames per second.
    pub fps: u32,
    /// Starting noise as raw little-endian f32 (C, H, W), for exact comparisons with other implementations.
    #[serde(skip)]
    pub noise: Option<Vec<f32>>,
    /// Debug overrides for tiny test models: heads, activations and similar.
    #[serde(skip)]
    pub tweaks: Tweaks,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            prompt: String::new(),
            negative: String::new(),
            width: 1024,
            height: 1024,
            steps: 20,
            cfg: 7.0,
            guidance: 3.5,
            sampler: Sampler::Euler,
            schedule: Schedule::Normal,
            seed: 0,
            init: None,
            mask: None,
            last: None,
            strength: 0.75,
            v_prediction: None,
            clip_skip: 0,
            shift: None,
            frames: 33,
            fps: 16,
            noise: None,
            tweaks: Tweaks::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Tweaks {
    pub family: Option<Family>,
    pub unet_heads: Option<usize>,
    pub unet_head_width: Option<usize>,
    pub vae_groups: Option<usize>,
    pub latent_scale: Option<(f32, f32)>,
    pub mmdit_heads: Option<usize>,
    pub flux_axes: Option<[usize; 3]>,
    pub flux_heads: Option<usize>,
    pub wan_heads: Option<usize>,
    pub clip_vision_heads: Option<usize>,
    pub clip_quick_gelu: Option<bool>,
    pub clip_heads: Option<usize>,
    pub clip_g_heads: Option<usize>,
    pub t5_head_dim: Option<usize>,
    pub clip_pad: Option<u32>,
    pub clip_g_pad: Option<u32>,
    pub t5_length: Option<usize>,
    pub tokenizer: Option<PathBuf>,
    pub tokenizer_g: Option<PathBuf>,
    pub tokenizer_t5: Option<PathBuf>,
    /// Write the final latents here (raw f32) before decoding.
    pub dump_latents: Option<PathBuf>,
    /// Write the text conditioning here (raw f32) for comparisons.
    pub dump_context: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub family: Family,
    pub width: usize,
    pub height: usize,
    pub steps: usize,
    pub seconds: f32,
    pub seed: u64,
}

/// The discrete SD noise levels: sigma for each of the 1000 training timesteps.
fn discrete_sigmas() -> Vec<f64> {
    let (start, end) = (0.00085f64.sqrt(), 0.012f64.sqrt());
    let mut product = 1.0f64;
    (0..1000)
        .map(|i| {
            let beta = (start + (end - start) * i as f64 / 999.0).powi(2);
            product *= 1.0 - beta;
            ((1.0 - product) / product).sqrt()
        })
        .collect()
}

fn interp(t: f64, sigmas: &[f64]) -> f64 {
    let t = t.clamp(0.0, (sigmas.len() - 1) as f64);
    let (i, f) = (t.floor() as usize, t.fract());
    if i + 1 >= sigmas.len() { sigmas[i] } else { sigmas[i] * (1.0 - f) + sigmas[i + 1] * f }
}

fn sigma_to_t(sigma: f64, sigmas: &[f64]) -> f64 {
    let ls = sigma.ln();
    let logs: Vec<f64> = sigmas.iter().map(|s| s.ln()).collect();
    let i = logs.iter().rposition(|&l| l <= ls).unwrap_or(0).min(logs.len() - 2);
    let (lo, hi) = (logs[i], logs[i + 1]);
    let w = ((lo - ls) / (lo - hi)).clamp(0.0, 1.0);
    i as f64 + w
}

/// Timesteps and noise levels (one more level than steps, ending at 0) for the discrete schedule.
fn discrete_schedule(steps: usize, schedule: Schedule) -> (Vec<f64>, Vec<f64>) {
    let all = discrete_sigmas();
    let n = steps.max(1);
    let timesteps: Vec<f64> = match schedule {
        Schedule::Normal => (0..n).map(|i| 999.0 * (1.0 - i as f64 / (n - 1).max(1) as f64)).collect(),
        Schedule::Trailing => (0..n).map(|i| (1000.0 - i as f64 * 1000.0 / n as f64).round() - 1.0).collect(),
        Schedule::Leading => {
            let ratio = 1000 / n;
            (0..n).rev().map(|i| (i * ratio) as f64 + 1.0).collect()
        }
        Schedule::Karras => {
            let (lo, hi) = (all[0], all[999]);
            let rho = 7.0;
            let (a, b) = (hi.powf(1.0 / rho), lo.powf(1.0 / rho));
            let sigmas: Vec<f64> = (0..n).map(|i| (a + i as f64 / (n - 1).max(1) as f64 * (b - a)).powf(rho)).collect();
            let ts = sigmas.iter().map(|&s| sigma_to_t(s, &all)).collect();
            let mut sigmas = sigmas;
            sigmas.push(0.0);
            return (ts, sigmas);
        }
    };
    let mut sigmas: Vec<f64> = timesteps.iter().map(|&t| interp(t, &all)).collect();
    sigmas.push(0.0);
    (timesteps, sigmas)
}

/// Rectified-flow levels from 1 toward 0 (FLUX: `1..1/n`, then the shift), ending at 0.
fn flow_schedule(steps: usize, family: Family, shift: f32, mu: Option<f64>) -> Vec<f64> {
    let n = steps.max(1);
    let shifted = |s: f64| match mu {
        Some(mu) => mu.exp() / (mu.exp() + (1.0 / s - 1.0)),
        None => shift as f64 * s / (1.0 + (shift as f64 - 1.0) * s),
    };
    let mut sigmas: Vec<f64> = if family == Family::Flux {
        (0..n).map(|i| 1.0 + i as f64 * (1.0 / n as f64 - 1.0) / (n - 1).max(1) as f64).collect()
    } else {
        let lowest = shifted(1.0 / 1000.0);
        (0..n).map(|i| 1.0 + i as f64 * (lowest - 1.0) / (n - 1).max(1) as f64).collect()
    };
    sigmas.iter_mut().for_each(|s| *s = shifted(*s));
    sigmas.push(0.0);
    sigmas
}

struct Picture {
    rgb: Vec<f32>,
    w: usize,
    h: usize,
}

fn read_picture(bytes: &[u8], w: usize, h: usize) -> Result<Picture> {
    let img = image::load_from_memory(bytes).context("the starting picture could not be read")?.to_rgb8();
    let img = image::imageops::resize(&img, w as u32, h as u32, image::imageops::FilterType::Lanczos3);
    let mut rgb = vec![0.0f32; 3 * w * h];
    for (i, p) in img.pixels().enumerate() {
        for c in 0..3 {
            rgb[c * w * h + i] = p[c] as f32 / 127.5 - 1.0;
        }
    }
    Ok(Picture { rgb, w, h })
}

fn read_mask(bytes: &[u8], w: usize, h: usize) -> Result<Vec<f32>> {
    let img = image::load_from_memory(bytes).context("the mask could not be read")?.to_luma8();
    let img = image::imageops::resize(&img, w as u32, h as u32, image::imageops::FilterType::Triangle);
    Ok(img.pixels().map(|p| if p[0] >= 128 { 1.0 } else { 0.0 }).collect())
}

/// Width and height of a PNG/JPEG/WebP picture.
pub fn picture_size(bytes: &[u8]) -> Result<(usize, usize)> {
    let img = image::load_from_memory(bytes).context("the picture could not be read")?;
    Ok((img.width() as usize, img.height() as usize))
}

/// A mask PNG that is white inside `region` (x, y, width, height as fractions of the picture) and black elsewhere.
pub fn region_mask(w: usize, h: usize, region: [f32; 4]) -> Result<Vec<u8>> {
    let mut img = image::GrayImage::new(w as u32, h as u32);
    let (x0, y0) = ((region[0] * w as f32) as u32, (region[1] * h as f32) as u32);
    let (x1, y1) =
        (((region[0] + region[2]) * w as f32).ceil() as u32, ((region[1] + region[3]) * h as f32).ceil() as u32);
    for (x, y, p) in img.enumerate_pixels_mut() {
        p[0] = if x >= x0 && x < x1 && y >= y0 && y < y1 { 255 } else { 0 };
    }
    let mut out = Vec::new();
    image::DynamicImage::ImageLuma8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)?;
    Ok(out)
}

struct Conditioning {
    context: Vec<f32>,
    pooled: Vec<f32>,
    adm: Option<Vec<f32>>,
}

fn dump(path: &Option<PathBuf>, values: &[f32]) -> Result<()> {
    if let Some(p) = path {
        std::fs::write(p, values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn encode_text(
    bundle: &Bundle,
    family: Family,
    options: &Options,
    prompt: &str,
    (h, w, factor): (usize, usize, usize),
    context_dim: usize,
    adm_dim: usize,
    empty_zero: bool,
) -> Result<Conditioning> {
    let tw = &options.tweaks;
    let act = tw.clip_quick_gelu.map(|q| if q { clip::Act::Quick } else { clip::Act::Gelu });
    let tok_l = clip::Tokenizer::from_dir(tw.tokenizer.as_deref(), vocab::load)?;
    let tok_g = clip::Tokenizer::from_dir(tw.tokenizer_g.as_deref().or(tw.tokenizer.as_deref()), vocab::load)?;
    let zeros_if_empty = |mut c: Conditioning| {
        if empty_zero && prompt.trim().is_empty() {
            c.context.iter_mut().for_each(|v| *v = 0.0);
            c.pooled.iter_mut().for_each(|v| *v = 0.0);
            if let Some(a) = &mut c.adm {
                let p = c.pooled.len();
                a[..p].iter_mut().for_each(|v| *v = 0.0);
            }
        }
        c
    };
    match family {
        Family::Sd1 => {
            let v = bundle.clip_l().context("the checkpoint has no CLIP text encoder")?;
            let enc = clip::Clip::load(&v, act, tw.clip_heads)?;
            let ids = tok_l.ids(prompt, 77, tw.clip_pad.unwrap_or(tok_l.eos));
            let out = enc.encode(&ids, options.clip_skip.saturating_sub(1))?;
            Ok(Conditioning { context: out.last(), pooled: out.pooled, adm: None })
        }
        Family::Sd2 => {
            let v =
                bundle.clip_g().or_else(|| bundle.clip_l()).context("the checkpoint has no OpenCLIP text encoder")?;
            let enc = clip::Clip::load(&v, act, tw.clip_heads)?;
            let ids = tok_l.ids(prompt, 77, tw.clip_pad.unwrap_or(0));
            let out = enc.encode(&ids, 1 + options.clip_skip.saturating_sub(1))?;
            Ok(Conditioning { context: out.last(), pooled: out.pooled, adm: None })
        }
        Family::Sdxl | Family::Sd3 => {
            let lv = bundle.clip_l().context("CLIP-L is missing; add clip_l.safetensors")?;
            let gv = bundle.clip_g().context("CLIP-G is missing; add clip_g.safetensors")?;
            let l = clip::Clip::load(&lv, act, tw.clip_heads)?
                .encode(&tok_l.ids(prompt, 77, tw.clip_pad.unwrap_or(tok_l.eos)), 0)?;
            let g = clip::Clip::load(&gv, None, tw.clip_g_heads.or(tw.clip_heads))?
                .encode(&tok_g.ids(prompt, 77, tw.clip_g_pad.unwrap_or(0)), 0)?;
            let skip = 1 + options.clip_skip.saturating_sub(1);
            let (lh, gh) = (l.skipped(skip), g.skipped(skip));
            let pairs = ops::concat_columns(&lh, l.width, &gh, g.width);
            let g_pooled = g.projected.clone().unwrap_or_else(|| g.pooled.clone());
            if family == Family::Sdxl {
                let mut adm = g_pooled.clone();
                let each = adm_dim.saturating_sub(adm.len()) / 6;
                for v in [h * factor, w * factor, 0, 0, h * factor, w * factor] {
                    adm.extend(ops::timestep_embedding(v as f32, each, 10000.0));
                }
                return Ok(zeros_if_empty(Conditioning { context: pairs, pooled: g_pooled, adm: Some(adm) }));
            }
            let width = l.width + g.width;
            let mut context = Vec::with_capacity((77 + 256) * context_dim);
            for t in 0..77 {
                let row = &pairs[t * width..(t + 1) * width];
                context.extend(row.iter().copied().take(context_dim));
                context.extend(std::iter::repeat_n(0.0, context_dim.saturating_sub(width)));
            }
            match bundle.t5() {
                Some(v) => {
                    let enc = t5::T5::load(&v, tw.t5_head_dim)?;
                    ensure!(
                        enc.width == context_dim,
                        "this T5 encoder is {} wide but the model reads {context_dim}",
                        enc.width
                    );
                    let tok = t5::Tokenizer::from_dir(tw.tokenizer_t5.as_deref(), vocab::load)?;
                    context.extend(enc.encode(&tok.ids(prompt, tw.t5_length.unwrap_or(256)))?);
                }
                None => context.extend(std::iter::repeat_n(0.0, 77 * context_dim)),
            }
            let mut pooled = l.projected.clone().unwrap_or_else(|| l.pooled.clone());
            pooled.extend(g_pooled);
            Ok(Conditioning { context, pooled, adm: None })
        }
        Family::Flux => {
            let lv = bundle.clip_l().context("CLIP-L is missing; add clip_l.safetensors")?;
            let l = clip::Clip::load(&lv, act, tw.clip_heads)?
                .encode(&tok_l.ids(prompt, 77, tw.clip_pad.unwrap_or(tok_l.eos)), 0)?;
            let tv = bundle.t5().context("T5-XXL is missing; add a t5xxl file")?;
            let enc = t5::T5::load(&tv, tw.t5_head_dim)?;
            let tok = t5::Tokenizer::from_dir(tw.tokenizer_t5.as_deref(), vocab::load)?;
            let context = enc.encode(&tok.ids(prompt, tw.t5_length.unwrap_or(512)))?;
            Ok(Conditioning { context, pooled: l.pooled, adm: None })
        }
        Family::Wan => bail!("Wan reads its prompt with umT5 during video generation"),
        Family::ZImage => bail!("Z-Image reads its prompt with Qwen3 through the engine"),
        Family::Ltx2 => bail!("LTX-2 reads its prompt with Gemma 3 during video generation"),
    }
}

enum Denoiser<'a> {
    Unet(unet::Unet<'a>),
    Mmdit(mmdit::Mmdit<'a>),
    Flux(flux::Flux<'a>),
    ZImage(zimage::ZImage<'a>),
}

/// Makes one picture; returns PNG bytes.
pub fn generate(files: &Files, options: &Options, watch: &dyn Watch) -> Result<(Vec<u8>, Report)> {
    let started = std::time::Instant::now();
    ensure!(
        options.width >= 16 && options.height >= 16 && options.width <= 4096 && options.height <= 4096,
        "pictures are 16 to 4096 pixels on a side"
    );
    let tw = &options.tweaks;
    watch.stage("Loading the model");
    let bundle = Bundle::open(files)?;
    let main = find(std::slice::from_ref(&bundle.main), &MODEL_PREFIXES, |v| family_of(v).is_some())
        .context("this file holds no diffusion model Cascade knows (SD 1.x/2.x/XL, SD3 or FLUX)")?;
    let family = tw.family.unwrap_or(family_of(&main).unwrap());
    if family.video() {
        bail!("{} makes videos; use video generation for it", family.label());
    }
    let (scale, shift_latent) = tw.latent_scale.unwrap_or(family.latent_scale());
    let denoiser = match family {
        Family::Flux => {
            let mut f = flux::Flux::load(&main)?;
            if let Some(h) = tw.flux_heads {
                f.heads = h;
            }
            if let Some(a) = tw.flux_axes {
                f.set_axes(a);
            }
            Denoiser::Flux(f)
        }
        Family::ZImage => Denoiser::ZImage(zimage::ZImage::load(&main)?),
        Family::Sd3 => {
            let mut m = mmdit::Mmdit::load(&main)?;
            if let Some(h) = tw.mmdit_heads {
                m.set_heads(h);
            }
            Denoiser::Mmdit(m)
        }
        _ => Denoiser::Unet(unet::Unet::load(
            &main,
            tw.unet_heads.map(unet::Heads::Count).or(tw.unet_head_width.map(unet::Heads::Width)),
        )?),
    };
    let channels = match &denoiser {
        Denoiser::Unet(u) => u.out_channels,
        Denoiser::Mmdit(m) => m.in_channels,
        Denoiser::Flux(f) => f.in_channels / 4,
        Denoiser::ZImage(z) => z.in_channels,
    };
    let vae_view = bundle.vae(channels).context("the autoencoder is missing; add the VAE file for this model")?;
    let groups = tw.vae_groups.unwrap_or(32);
    let decoder = vae::Decoder::load(&vae_view, groups)?;
    let factor = decoder.factor();
    let multiple = factor * if family.flow() { 2 } else { 1 };
    let (width, height) = (options.width / multiple * multiple, options.height / multiple * multiple);
    let (lh, lw) = (height / factor, width / factor);
    watch.stage("Reading the prompt");
    let cfg = if family == Family::Flux { 1.0 } else { options.cfg };
    let (context_dim, adm_dim) = match &denoiser {
        Denoiser::Mmdit(m) => (m.context, 0),
        Denoiser::Flux(f) => (f.context, 0),
        Denoiser::Unet(u) => (u.context_dim, u.adm),
        Denoiser::ZImage(z) => (z.cap_dim, 0),
    };
    // Z-Image reads the prompt with Qwen3 through the engine; the others with their own text encoders.
    let read = |text: &str, empty_zero: bool| -> Result<Conditioning> {
        if family == Family::ZImage {
            let path = files.text_encoder.as_deref().context("Z-Image needs its Qwen3 text encoder (text_encoder)")?;
            let (context, width) = zimage::read_prompt(path, text)?;
            ensure!(width == context_dim, "this text encoder is {width} wide; Z-Image expects {context_dim}");
            return Ok(Conditioning { context, pooled: Vec::new(), adm: None });
        }
        encode_text(&bundle, family, options, text, (lh, lw, factor), context_dim, adm_dim, empty_zero)
    };
    let cond = read(&options.prompt, false)?;
    let uncond = if cfg > 1.0 { Some(read(&options.negative, family == Family::Sdxl)?) } else { None };
    dump(&tw.dump_context, &cond.context)?;
    if watch.cancelled() {
        bail!("stopped");
    }

    let count = channels * lh * lw;
    let mut rng = Noise::new(options.seed);
    let noise = match &options.noise {
        Some(n) => {
            ensure!(n.len() == count, "the starting noise has {} values, not {count}", n.len());
            n.clone()
        }
        None => rng.fill(count),
    };
    let init_latent = match &options.init {
        Some(bytes) => {
            watch.stage("Reading the picture");
            let pic = read_picture(bytes, width, height)?;
            let enc = vae::Encoder::load(&vae_view, groups)?;
            let (mean, _, _) = enc.encode(&pic.rgb, pic.h, pic.w)?;
            Some(mean.iter().map(|v| (v - shift_latent) * scale).collect::<Vec<f32>>())
        }
        None => None,
    };
    let mask = match (&options.mask, &init_latent) {
        (Some(m), Some(_)) => Some(read_mask(m, lw, lh)?),
        (Some(_), None) => bail!("inpainting needs the picture as well as the mask"),
        _ => None,
    };
    let inpaint_model = matches!(&denoiser, Denoiser::Unet(u) if u.in_channels == 9);
    let strength = if init_latent.is_some() && !(inpaint_model && mask.is_some()) {
        options.strength.clamp(0.0, 1.0)
    } else {
        1.0
    };

    let call = |x: &[f32], sigma: f64, t: f64| -> Result<Vec<f32>> {
        match &denoiser {
            Denoiser::Unet(u) => {
                let c_in = 1.0 / (sigma * sigma + 1.0).sqrt();
                let mut input: Vec<f32> = x.iter().map(|v| v * c_in as f32).collect();
                if inpaint_model {
                    let m = mask.clone().unwrap_or_else(|| vec![1.0; lh * lw]);
                    let base = init_latent.clone().unwrap_or_else(|| vec![0.0; count]);
                    let masked: Vec<f32> = base.iter().enumerate().map(|(i, v)| v * (1.0 - m[i % (lh * lw)])).collect();
                    input.extend_from_slice(&m);
                    input.extend(masked);
                }
                let run = |c: &Conditioning| u.forward(&input, lh, lw, t as f32, &c.context, c.adm.as_deref());
                let mut out = run(&cond)?;
                if let Some(un) = &uncond {
                    let o2 = run(un)?;
                    out.iter_mut().zip(&o2).for_each(|(c, u)| *c = u + cfg * (*c - u));
                }
                let v_pred = options.v_prediction.unwrap_or(false);
                Ok(if v_pred {
                    let (skip, outc) = (1.0 / (sigma * sigma + 1.0), -sigma / (sigma * sigma + 1.0).sqrt());
                    x.iter().zip(&out).map(|(x, v)| (*x as f64 * skip + *v as f64 * outc) as f32).collect()
                } else {
                    x.iter().zip(&out).map(|(x, e)| x - sigma as f32 * e).collect()
                })
            }
            Denoiser::Mmdit(m) => {
                let run = |c: &Conditioning| m.forward(x, lh, lw, sigma as f32, &c.context, &c.pooled);
                let mut out = run(&cond)?;
                if let Some(un) = &uncond {
                    let o2 = run(un)?;
                    out.iter_mut().zip(&o2).for_each(|(c, u)| *c = u + cfg * (*c - u));
                }
                Ok(out)
            }
            Denoiser::ZImage(z) => {
                let mut out = z.forward(x, channels, lh, lw, sigma as f32, &cond.context)?;
                if let Some(un) = &uncond {
                    let o2 = z.forward(x, channels, lh, lw, sigma as f32, &un.context)?;
                    out.iter_mut().zip(&o2).for_each(|(c, u)| *c = u + cfg * (*c - u));
                }
                Ok(out)
            }
            Denoiser::Flux(f) => {
                let (tokens, ids) = flux::pack(x, channels, lh, lw, 0.0);
                let out = f.forward(&tokens, &ids, &cond.context, &cond.pooled, sigma as f32, options.guidance)?;
                Ok(flux::unpack(&out, channels, lh, lw))
            }
        }
    };

    let steps = options.steps.max(1);
    let mut x: Vec<f32>;
    if family.flow() {
        let mu = if family == Family::Flux && matches!(&denoiser, Denoiser::Flux(f) if f.guided()) {
            let seq = (lh / 2 * lw / 2) as f64;
            let m = (1.15 - 0.5) / (4096.0 - 256.0);
            Some(seq * m + (0.5 - m * 256.0))
        } else {
            None
        };
        let shift = options.shift.unwrap_or(if matches!(family, Family::Sd3 | Family::ZImage) { 3.0 } else { 1.0 });
        let sigmas = flow_schedule(steps, family, shift, mu);
        let start = steps - ((steps as f32 * strength) as usize).min(steps);
        x = match &init_latent {
            Some(l) if start > 0 => l
                .iter()
                .zip(&noise)
                .map(|(l, n)| (sigmas[start] as f32) * n + (1.0 - sigmas[start] as f32) * l)
                .collect(),
            _ => noise.clone(),
        };
        for i in start..steps {
            if watch.cancelled() {
                bail!("stopped");
            }
            let v = call(&x, sigmas[i], sigmas[i] * 1000.0)?;
            let dt = (sigmas[i + 1] - sigmas[i]) as f32;
            if options.sampler == Sampler::Heun && sigmas[i + 1] > 0.0 {
                // Heun on the flow: average the velocity here and at the Euler guess for the next level.
                let guess: Vec<f32> = x.iter().zip(&v).map(|(x, v)| x + dt * v).collect();
                let v2 = call(&guess, sigmas[i + 1], sigmas[i + 1] * 1000.0)?;
                x.iter_mut().zip(v.iter().zip(&v2)).for_each(|(x, (a, b))| *x += dt * (a + b) / 2.0);
            } else {
                x.iter_mut().zip(&v).for_each(|(x, v)| *x += dt * v);
            }
            if let (Some(m), Some(l)) = (&mask, &init_latent) {
                let s = sigmas[i + 1] as f32;
                for (j, xv) in x.iter_mut().enumerate() {
                    let keep = 1.0 - m[j % (lh * lw)];
                    *xv = keep * (s * noise[j] + (1.0 - s) * l[j]) + (1.0 - keep) * *xv;
                }
            }
            watch.step(i + 1 - start, steps - start);
        }
    } else {
        let schedule = options.schedule;
        let (timesteps, sigmas) = discrete_schedule(steps, schedule);
        let start = steps - ((steps as f32 * strength) as usize).min(steps);
        let s0 = sigmas[start];
        let init_scale =
            if schedule == Schedule::Leading && init_latent.is_none() { (s0 * s0 + 1.0).sqrt() } else { s0 };
        x = match &init_latent {
            Some(l) if !inpaint_model || mask.is_none() => {
                l.iter().zip(&noise).map(|(l, n)| l + n * s0 as f32).collect()
            }
            _ => noise.iter().map(|n| n * init_scale as f32).collect(),
        };
        let mut previous: Option<Vec<f32>> = None;
        for i in start..steps {
            if watch.cancelled() {
                bail!("stopped");
            }
            let (s, sn) = (sigmas[i], sigmas[i + 1]);
            let denoised = call(&x, s, timesteps[i])?;
            let all_sigmas = discrete_sigmas();
            // The model at another noise level (the second-order samplers' extra call).
            let at = |x: &[f32], sigma: f64| call(x, sigma, sigma_to_t(sigma, &all_sigmas));
            match options.sampler {
                Sampler::Heun => {
                    let d: Vec<f64> = x.iter().zip(&denoised).map(|(x, d)| (*x as f64 - *d as f64) / s).collect();
                    let x2: Vec<f32> = x.iter().zip(&d).map(|(x, d)| (*x as f64 + d * (sn - s)) as f32).collect();
                    if sn == 0.0 {
                        x = x2;
                    } else {
                        let den2 = call(
                            &x2,
                            sn,
                            timesteps.get(i + 1).copied().unwrap_or_else(|| sigma_to_t(sn, &all_sigmas)),
                        )?;
                        for (((xv, d), x2), d2) in x.iter_mut().zip(&d).zip(&x2).zip(&den2) {
                            let d2 = (*x2 as f64 - *d2 as f64) / sn;
                            *xv = (*xv as f64 + (d + d2) / 2.0 * (sn - s)) as f32;
                        }
                    }
                }
                Sampler::Dpm2 => {
                    let d: Vec<f64> = x.iter().zip(&denoised).map(|(x, d)| (*x as f64 - *d as f64) / s).collect();
                    if sn == 0.0 {
                        x.iter_mut().zip(&d).for_each(|(xv, d)| *xv = (*xv as f64 + d * (sn - s)) as f32);
                    } else {
                        let mid = ((s.ln() + sn.ln()) / 2.0).exp();
                        let x2: Vec<f32> = x.iter().zip(&d).map(|(x, d)| (*x as f64 + d * (mid - s)) as f32).collect();
                        let den2 = at(&x2, mid)?;
                        for ((xv, x2), d2) in x.iter_mut().zip(&x2).zip(&den2) {
                            let d2 = (*x2 as f64 - *d2 as f64) / mid;
                            *xv = (*xv as f64 + d2 * (sn - s)) as f32;
                        }
                    }
                }
                Sampler::DpmPp2sA => {
                    let up = if sn > 0.0 { (sn * sn * (s * s - sn * sn) / (s * s)).sqrt() } else { 0.0 };
                    let down = (sn * sn - up * up).max(0.0).sqrt();
                    if down == 0.0 {
                        x.iter_mut().zip(&denoised).for_each(|(xv, d)| {
                            let deriv = (*xv as f64 - *d as f64) / s;
                            *xv = (*xv as f64 + deriv * (down - s)) as f32;
                        });
                    } else {
                        let (t, tn) = (-s.ln(), -down.ln());
                        let h = tn - t;
                        let mid = (-(t + 0.5 * h)).exp();
                        let x2: Vec<f32> = x
                            .iter()
                            .zip(&denoised)
                            .map(|(x, d)| ((mid / s) * *x as f64 - (-h * 0.5).exp_m1() * *d as f64) as f32)
                            .collect();
                        let den2 = at(&x2, mid)?;
                        for (xv, d2) in x.iter_mut().zip(&den2) {
                            *xv = ((down / s) * *xv as f64 - (-h).exp_m1() * *d2 as f64) as f32;
                        }
                    }
                    if sn > 0.0 {
                        let fresh = rng.fill(count);
                        x.iter_mut().zip(&fresh).for_each(|(xv, r)| *xv += r * up as f32);
                    }
                }
                Sampler::Lcm => {
                    x = denoised.clone();
                    if sn > 0.0 {
                        let fresh = rng.fill(count);
                        x.iter_mut().zip(&fresh).for_each(|(xv, r)| *xv += r * sn as f32);
                    }
                }
                Sampler::Euler => {
                    for (xv, d) in x.iter_mut().zip(&denoised) {
                        let deriv = (*xv as f64 - *d as f64) / s;
                        *xv = (*xv as f64 + deriv * (sn - s)) as f32;
                    }
                }
                Sampler::EulerA => {
                    let up = if sn > 0.0 { (sn * sn * (s * s - sn * sn) / (s * s)).sqrt() } else { 0.0 };
                    let down = (sn * sn - up * up).max(0.0).sqrt();
                    let fresh = rng.fill(count);
                    for ((xv, d), r) in x.iter_mut().zip(&denoised).zip(&fresh) {
                        let deriv = (*xv as f64 - *d as f64) / s;
                        *xv = (*xv as f64 + deriv * (down - s) + *r as f64 * up) as f32;
                    }
                }
                Sampler::DpmPp2m => {
                    let t = -s.ln();
                    if sn == 0.0 {
                        x = denoised.clone();
                    } else {
                        let tn = -sn.ln();
                        let h = tn - t;
                        let ratio = sn / s;
                        let e = (-h).exp_m1();
                        match &previous {
                            Some(old) if i > start => {
                                let h_last = t - (-sigmas[i - 1].ln());
                                let r = h_last / h;
                                for ((xv, d), o) in x.iter_mut().zip(&denoised).zip(old) {
                                    let dd = (1.0 + 1.0 / (2.0 * r)) * *d as f64 - (1.0 / (2.0 * r)) * *o as f64;
                                    *xv = (ratio * *xv as f64 - e * dd) as f32;
                                }
                            }
                            _ => {
                                for (xv, d) in x.iter_mut().zip(&denoised) {
                                    *xv = (ratio * *xv as f64 - e * *d as f64) as f32;
                                }
                            }
                        }
                    }
                    previous = Some(denoised.clone());
                }
            }
            if let (Some(m), Some(l)) = (&mask, &init_latent)
                && !inpaint_model
            {
                for (j, xv) in x.iter_mut().enumerate() {
                    let keep = 1.0 - m[j % (lh * lw)];
                    *xv = keep * (l[j] + noise[j] * sn as f32) + (1.0 - keep) * *xv;
                }
            }
            watch.step(i + 1 - start, steps - start);
        }
    }
    dump(&tw.dump_latents, &x)?;
    watch.stage("Drawing the picture");
    let z: Vec<f32> = x.iter().map(|v| v / scale + shift_latent).collect();
    let taesd_store = match &files.taesd {
        Some(path) => Some(store::Store::open(&[path.as_path()])?),
        None => None,
    };
    let (mut rgb, h, w) = match &taesd_store {
        // TAESD reads the latents the diffusion model works in, not the full autoencoder's unscaled ones.
        Some(st) => {
            let tiny = taesd::Decoder::load(&st.view("")).context("this is not a TAESD decoder")?;
            ensure!(
                tiny.channels() == channels,
                "this TAESD decodes {}-channel latents; the model makes {channels}",
                tiny.channels()
            );
            tiny.decode(&x, lh, lw)?
        }
        None => decoder.decode(&z, lh, lw)?,
    };
    rgb.iter_mut().for_each(|v| *v = v.clamp(-1.0, 1.0));
    let png = encode_png(&rgb, w, h)?;
    Ok((
        png,
        Report { family, width: w, height: h, steps, seconds: started.elapsed().as_secs_f32(), seed: options.seed },
    ))
}

/// A finished video: RGB frames, 8 bits per channel, row after row, and its sound when the model makes one.
pub struct Video {
    pub frames: Vec<Vec<u8>>,
    pub width: usize,
    pub height: usize,
    pub fps: u32,
    pub audio: Option<Soundtrack>,
}

/// One list of samples per channel.
pub struct Soundtrack {
    pub channels: Vec<Vec<f32>>,
    pub rate: u32,
}

fn load_wan<'a>(store: &'a Store, heads: Option<usize>) -> Result<wan::Wan<'a>> {
    let v = find(std::slice::from_ref(store), &MODEL_PREFIXES, wan::present)
        .context("this file holds no Wan text-to-video model")?;
    let mut model = wan::Wan::load(&v)?;
    if let Some(h) = heads {
        model.heads = h;
    }
    Ok(model)
}

/// A picture scaled to cover `w`×`h` and cut to it, as RGB in -1..1 (3, h, w), and the cut picture itself.
fn read_cover(bytes: &[u8], w: usize, h: usize) -> Result<(Vec<f32>, image::RgbImage)> {
    let img = image::load_from_memory(bytes).context("the picture could not be read")?.to_rgb8();
    let (iw, ih) = img.dimensions();
    let scale = (w as f64 / iw as f64).max(h as f64 / ih as f64);
    let (nw, nh) =
        (((iw as f64 * scale).round() as u32).max(w as u32), ((ih as f64 * scale).round() as u32).max(h as u32));
    let resized = if (nw, nh) == (iw, ih) {
        img
    } else {
        image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Lanczos3)
    };
    let cut =
        image::imageops::crop_imm(&resized, (nw - w as u32) / 2, (nh - h as u32) / 2, w as u32, h as u32).to_image();
    let mut rgb = vec![0.0f32; 3 * w * h];
    for (i, p) in cut.pixels().enumerate() {
        for c in 0..3 {
            rgb[c * w * h + i] = p[c] as f32 / 127.5 - 1.0;
        }
    }
    Ok((rgb, cut))
}

/// Makes a video with Wan: from text (T2V), from a first picture and optionally a last one (`options.init`,
/// `options.last`; Wan 2.1 I2V/FLF2V, Wan 2.2 I2V A14B) or from text and an optional first picture (Wan 2.2 TI2V
/// 5B). Wan 2.2 A14B comes as two models: `files.model` for the high-noise steps and `files.low_noise` for the rest.
pub fn generate_video(files: &Files, options: &Options, watch: &dyn Watch) -> Result<(Video, Report)> {
    if inspect(&files.model).ok() == Some(Part::Model(Family::Ltx2)) {
        return ltx2_job::generate_ltx2(files, options, watch);
    }
    let started = std::time::Instant::now();
    ensure!(
        options.width >= 16 && options.height >= 16 && options.width <= 2048 && options.height <= 2048,
        "videos are 16 to 2048 pixels on a side"
    );
    let tw = &options.tweaks;
    watch.stage("Loading the model");
    let main_store = open_main(files)?;
    let model = load_wan(&main_store, tw.wan_heads)?;
    let low_store = files.low_noise.as_deref().map(|p| Store::open(&[p])).transpose()?;
    let low = low_store.as_ref().map(|s| load_wan(s, tw.wan_heads)).transpose()?;
    let vae_store = Store::open(&[files
        .vae
        .as_deref()
        .context("the Wan autoencoder is missing; add wan_2.1_vae (or wan2.2_vae for TI2V 5B)")?])?;
    let vae_view = find(std::slice::from_ref(&vae_store), &["", "vae.", "first_stage_model."], wan::decoder_present)
        .context("this file is not a Wan autoencoder")?;
    let mut decoder = wan::Decoder::load(&vae_view)?;
    let channels = model.latent_channels();
    ensure!(
        decoder.channels() == channels,
        "this model needs the {} autoencoder, not the one with {} channels",
        if channels == 48 { "Wan 2.2" } else { "Wan 2.1" },
        decoder.channels()
    );
    let [pt, ph, pw] = model.patch_size();
    let factor = decoder.factor();
    let multiple = factor * ph.max(pw);
    let (width, height) = (options.width / multiple * multiple, options.height / multiple * multiple);
    ensure!(width > 0 && height > 0, "videos for this model are at least {multiple} pixels on a side");
    let frames = (options.frames.max(1) - 1) / 4 * 4 + 1;
    let size = ((frames - 1) / 4 + 1, height / factor, width / factor);
    let (lf, lh, lw) = size;
    let plane = lf * lh * lw;
    let (mean, std) = wan::latent_stats(channels).unwrap_or((&[], &[]));
    let normalize = |z: &mut [f32], frames: usize| {
        let per = z.len() / channels.max(1) / frames.max(1);
        if !mean.is_empty() {
            z.iter_mut().enumerate().for_each(|(j, v)| {
                let c = j / (frames * per);
                *v = (*v - mean[c]) / std[c];
            });
        }
    };

    // Pictures the video starts (and ends) from.
    let wants_picture = model.in_channels == 36;
    ensure!(!wants_picture || options.init.is_some(), "this model makes video from a picture; add a first frame");
    let mut condition: Option<Vec<f32>> = None;
    let mut first_latent: Option<Vec<f32>> = None;
    let mut image_tokens: Option<(Vec<f32>, usize)> = None;
    if let Some(first) = options.init.as_deref().filter(|_| model.in_channels != 16) {
        watch.stage("Reading the picture");
        ensure!(
            wan::encoder_present(&vae_view),
            "this autoencoder file has no encoder, which a video from a picture needs"
        );
        let mut encoder = wan::Encoder::load(&vae_view)?;
        let (first_rgb, first_cut) = read_cover(first, width, height)?;
        let last = options.last.as_deref().map(|b| read_cover(b, width, height)).transpose()?;
        if wants_picture {
            let zero = vec![0.0f32; 3 * width * height];
            let mut video = vec![first_rgb.clone()];
            video.extend(std::iter::repeat_n(zero, frames - 1 - usize::from(last.is_some())));
            if let Some((rgb, _)) = &last {
                video.push(rgb.clone());
            }
            let (mut z, zf, zh, zw) = encoder.encode(&video, height, width)?;
            ensure!((zf, zh, zw) == size, "the autoencoder made latents of an unexpected size");
            normalize(&mut z, zf);
            let area = lh * lw;
            let mut mask = vec![0.0f32; 4 * plane];
            for c in 0..4 {
                mask[(c * lf) * area..(c * lf + 1) * area].iter_mut().for_each(|m| *m = 1.0);
            }
            if last.is_some() {
                mask[(3 * lf + lf - 1) * area..(3 * lf + lf) * area].iter_mut().for_each(|m| *m = 1.0);
            }
            mask.extend(z);
            condition = Some(mask);
            if model.reads_clip() {
                let clip_path = files
                    .clip_vision
                    .as_deref()
                    .context("this model also reads the picture with CLIP; add clip_vision_h.safetensors")?;
                let clip_store = Store::open(&[clip_path])?;
                let view = find(std::slice::from_ref(&clip_store), &["", "clip_vision."], clip::vision_present)
                    .context("this file is not a CLIP vision model")?;
                let vision = clip::Vision::load(&view, None, tw.clip_vision_heads)?;
                let (mut tokens, mut count) = vision.encode(&clip::vision_pixels(&first_cut, vision.image_size), 1)?;
                if let Some((_, cut)) = &last {
                    let (more, n) = vision.encode(&clip::vision_pixels(cut, vision.image_size), 1)?;
                    tokens.extend(more);
                    count += n;
                }
                image_tokens = Some((model.project_image(&tokens, count)?, count));
            }
        } else {
            let (mut z, zf, _, _) = encoder.encode(&[first_rgb], height, width)?;
            normalize(&mut z, zf);
            first_latent = Some(z);
        }
    }

    let t5_store =
        Store::open(&[files.t5.as_deref().context("the umT5-XXL text encoder is missing; add umt5_xxl")?])?;
    let t5_view = find(std::slice::from_ref(&t5_store), &["", "text_encoders.umt5xxl.transformer."], t5::present)
        .context("this file is not the umT5-XXL text encoder")?;
    watch.stage("Reading the prompt");
    let encoder = t5::T5::load(&t5_view, tw.t5_head_dim)?;
    ensure!(
        encoder.width == model.text_width,
        "the text encoder gives {} values per token but the model reads {}",
        encoder.width,
        model.text_width
    );
    let tokenizer = match &tw.tokenizer_t5 {
        Some(dir) => t5::Tokenizer::from_dir(Some(dir), vocab::load)?,
        None => t5::Tokenizer::umt5(vocab::load)?,
    };
    let length = tw.t5_length.unwrap_or(512);
    // Wan reads the prompt's own tokens and zeros after them, not the encoder's output for padding.
    let encode = |text: &str| -> Result<Vec<f32>> {
        let mut ids: Vec<u32> = tokenizer.encode(text).into_iter().take(length - 1).collect();
        ids.push(tokenizer.eos);
        let mut hidden = encoder.encode(&ids)?;
        hidden.resize(length * encoder.width, 0.0);
        Ok(hidden)
    };
    let cond = encode(&options.prompt)?;
    dump(&tw.dump_context, &cond)?;
    let cfg = options.cfg;
    let uncond = if cfg > 1.0 { Some(encode(&options.negative)?) } else { None };
    drop(encoder);

    let count = channels * plane;
    let noise = match &options.noise {
        Some(n) => {
            ensure!(n.len() == count, "the starting noise has {} values instead of {count}", n.len());
            n.clone()
        }
        None => Noise::new(options.seed).fill(count),
    };
    // Wan 2.2 TI2V keeps the first latent frame on the picture and tells the model those tokens are clean.
    let keep_first = |x: &mut [f32]| {
        if let Some(z) = &first_latent {
            let area = lh * lw;
            for c in 0..channels {
                x[c * plane..c * plane + area].copy_from_slice(&z[c * area..(c + 1) * area]);
            }
        }
    };
    let first_tokens = lh / ph * (lw / pw);
    let steps = options.steps.max(1);
    let sigmas = flow_schedule(steps, Family::Wan, options.shift.unwrap_or(5.0), None);
    let mut x = noise;
    keep_first(&mut x);
    let image = image_tokens.as_ref().map(|(t, n)| (t.as_slice(), *n));
    for i in 0..steps {
        if watch.cancelled() {
            bail!("stopped");
        }
        let m = match &low {
            Some(l) if sigmas[i] < 0.875 => l,
            _ => &model,
        };
        let t = (sigmas[i] * 1000.0) as f32;
        let per_token: Vec<f32> = if first_latent.is_some() {
            (0..lf / pt * first_tokens).map(|j| if j < first_tokens { 0.0 } else { t }).collect()
        } else {
            Vec::new()
        };
        let steps_of = || if first_latent.is_some() { wan::Steps::PerToken(&per_token) } else { wan::Steps::All(t) };
        let input = match &condition {
            Some(y) => [x.as_slice(), y.as_slice()].concat(),
            None => x.clone(),
        };
        let mut v = m.forward(&input, size, steps_of(), &cond, length, image)?;
        if let Some(u) = &uncond {
            let vu = m.forward(&input, size, steps_of(), u, length, image)?;
            v.iter_mut().zip(&vu).for_each(|(c, u)| *c = u + cfg * (*c - u));
        }
        let dt = (sigmas[i + 1] - sigmas[i]) as f32;
        x.iter_mut().zip(&v).for_each(|(x, v)| *x += dt * v);
        keep_first(&mut x);
        watch.step(i + 1, steps);
    }
    dump(&tw.dump_latents, &x)?;
    drop((model, low));
    watch.stage("Drawing the video");
    let z: Vec<f32> = if mean.is_empty() {
        x
    } else {
        x.iter().enumerate().map(|(j, v)| v * std[j / plane] + mean[j / plane]).collect()
    };
    let (pictures, h, w) = decoder.decode(&z, size, |done, total| watch.step(done, total))?;
    let frames = pictures
        .iter()
        .map(|p| {
            let n = h * w;
            (0..n * 3).map(|j| ((p[(j % 3) * n + j / 3] + 1.0) * 127.5).round().clamp(0.0, 255.0) as u8).collect()
        })
        .collect();
    let report = Report {
        family: Family::Wan,
        width: w,
        height: h,
        steps,
        seconds: started.elapsed().as_secs_f32(),
        seed: options.seed,
    };
    Ok((Video { frames, width: w, height: h, fps: options.fps.max(1), audio: None }, report))
}

#[allow(clippy::large_enum_variant)]
#[derive(Subcommand, Debug)]
pub enum ImageCommand {
    /// Make a picture from a prompt.
    #[doc = " Make a picture from a prompt."]
    Generate(GenerateArgs),
    /// Tell what a weights file is (a diffusion model, a text encoder or an autoencoder).
    #[doc = " Tell what a weights file is (a diffusion model, a text encoder or an autoencoder)."]
    Inspect { path: PathBuf },
    /// Enlarge a picture with an ESRGAN model (Real-ESRGAN x4plus or x2plus).
    #[doc = " Enlarge a picture with an ESRGAN model (Real-ESRGAN x4plus or x2plus)."]
    Upscale {
        #[arg(long)]
        model: PathBuf,
        input: PathBuf,
        output: PathBuf,
        #[arg(long, default_value_t = 192)]
        tile: usize,
    },
    /// Picture models on this computer and the parts matched to each.
    #[doc = " Picture models on this computer and the parts matched to each."]
    List,
    /// Token ids of the built-in CLIP or T5 tokenizer, for checking them.
    #[doc = " Token ids of the built-in CLIP or T5 tokenizer, for checking them."]
    #[command(hide = true)]
    Tokens {
        #[arg(long)]
        t5: bool,
        text: String,
    },
}

#[derive(Args, Debug)]
pub struct GenerateArgs {
    #[arg(long)]
    pub model: PathBuf,
    #[arg(long)]
    pub vae: Option<PathBuf>,
    #[arg(long)]
    pub clip_l: Option<PathBuf>,
    #[arg(long)]
    pub clip_g: Option<PathBuf>,
    #[arg(long)]
    pub t5: Option<PathBuf>,
    /// Wan 2.2 A14B: the low-noise model (`--model` is the high-noise one).
    #[doc = " Wan 2.2 A14B: the low-noise model (`--model` is the high-noise one)."]
    #[arg(long)]
    pub low_noise: Option<PathBuf>,
    /// Wan 2.1 I2V/FLF2V: the CLIP vision model (clip_vision_h).
    #[doc = " Wan 2.1 I2V/FLF2V: the CLIP vision model (clip_vision_h)."]
    #[arg(long)]
    pub clip_vision: Option<PathBuf>,
    /// LTX-2: Gemma 3 12B, which reads the prompt.
    #[doc = " LTX-2: Gemma 3 12B, which reads the prompt."]
    #[arg(long)]
    pub text_encoder: Option<PathBuf>,
    /// LTX-2: the audio autoencoder and vocoder file.
    #[doc = " LTX-2: the audio autoencoder and vocoder file."]
    #[arg(long)]
    pub audio_vae: Option<PathBuf>,
    /// LTX-2: the embeddings connectors file.
    #[doc = " LTX-2: the embeddings connectors file."]
    #[arg(long)]
    pub connectors: Option<PathBuf>,
    /// A TAESD decoder (taesd, taesdxl, taesd3, taef1) for much faster drawing.
    #[doc = " A TAESD decoder (taesd, taesdxl, taesd3, taef1) for much faster drawing."]
    #[arg(long)]
    pub taesd: Option<PathBuf>,
    /// A LoRA to merge, as `path` or `path:strength` (repeatable).
    #[doc = " A LoRA to merge, as `path` or `path:strength` (repeatable)."]
    #[arg(long = "lora")]
    pub loras: Vec<String>,
    /// Video models: the picture the video ends on.
    #[doc = " Video models: the picture the video ends on."]
    #[arg(long)]
    pub last: Option<PathBuf>,
    #[arg(long, short)]
    pub prompt: String,
    #[arg(long, default_value = "")]
    pub negative: String,
    #[arg(long, default_value_t = 1024)]
    pub width: usize,
    #[arg(long, default_value_t = 1024)]
    pub height: usize,
    #[arg(long, default_value_t = 20)]
    pub steps: usize,
    #[arg(long, default_value_t = 7.0)]
    pub cfg: f32,
    #[arg(long, default_value_t = 3.5)]
    pub guidance: f32,
    #[arg(long, value_enum, default_value_t = Sampler::Euler)]
    pub sampler: Sampler,
    #[arg(long, value_enum, default_value_t = Schedule::Normal)]
    pub schedule: Schedule,
    #[arg(long, default_value_t = 0)]
    pub seed: u64,
    #[arg(long)]
    pub init: Option<PathBuf>,
    #[arg(long)]
    pub mask: Option<PathBuf>,
    #[arg(long, default_value_t = 0.75)]
    pub strength: f32,
    #[arg(long)]
    pub v_prediction: bool,
    #[arg(long, default_value_t = 0)]
    pub clip_skip: usize,
    #[arg(long)]
    pub shift: Option<f32>,
    /// Video length in frames (video models).
    #[doc = " Video length in frames (video models)."]
    #[arg(long, default_value_t = 33)]
    pub frames: usize,
    #[arg(long, default_value_t = 16)]
    pub fps: u32,
    /// The picture to write; for video models a folder of numbered PNG frames.
    #[doc = " The picture to write; for video models a folder of numbered PNG frames."]
    #[arg(long, short, default_value = "picture.png")]
    pub out: PathBuf,
    /// Raw f32 starting noise (C, H/8, W/8).
    #[doc = " Raw f32 starting noise (C, H/8, W/8)."]
    #[arg(long, hide = true)]
    pub noise: Option<PathBuf>,
    /// JSON debug overrides (see `Tweaks`).
    #[doc = " JSON debug overrides (see `Tweaks`)."]
    #[arg(long, hide = true)]
    pub tweaks: Option<PathBuf>,
    /// Ready-made looks to add (camera moves, effects, styles; see `presets.rs`), repeatable: `--look orbit`.
    #[doc = " Ready-made looks to add (camera moves, effects, styles; see `presets.rs`), repeatable: `--look orbit`."]
    #[arg(long = "look")]
    pub looks: Vec<String>,
}

struct Printer;
impl Watch for Printer {
    fn stage(&self, what: &str) {
        eprintln!("{what}…");
    }
    fn step(&self, done: usize, total: usize) {
        eprintln!("step {done}/{total}");
    }
}

pub fn handle(workspace: &Path, command: ImageCommand) -> Result<()> {
    match command {
        ImageCommand::List => {
            for m in catalog::models(&crate::model::folders::files(workspace)) {
                println!(
                    "{}\t{}\t{}{}",
                    m.family.label(),
                    m.label,
                    m.files.model.display(),
                    if m.missing.is_empty() { String::new() } else { format!("\tneeds {}", m.missing.join(", ")) }
                );
            }
            Ok(())
        }
        ImageCommand::Tokens { t5, text } => {
            let ids = if t5 {
                t5::Tokenizer::builtin(vocab::load)?.encode(&text)
            } else {
                clip::Tokenizer::builtin(vocab::load)?.encode(&text)
            };
            println!("{}", serde_json::to_string(&ids)?);
            Ok(())
        }
        ImageCommand::Upscale { model, input, output, tile } => {
            let png = esrgan::upscale_file(&model, &std::fs::read(&input)?, tile)?;
            std::fs::write(&output, png)?;
            println!("{}", output.display());
            Ok(())
        }
        ImageCommand::Inspect { path } => {
            println!("{}", serde_json::to_string(&inspect(&path)?)?);
            Ok(())
        }
        ImageCommand::Generate(a) => {
            let files = Files {
                model: a.model,
                vae: a.vae,
                clip_l: a.clip_l,
                clip_g: a.clip_g,
                t5: a.t5,
                low_noise: a.low_noise,
                clip_vision: a.clip_vision,
                text_encoder: a.text_encoder,
                audio_vae: a.audio_vae,
                connectors: a.connectors,
                taesd: a.taesd,
                loras: a
                    .loras
                    .iter()
                    .map(|l| match l.rsplit_once(':') {
                        Some((p, s)) if s.parse::<f32>().is_ok() => (PathBuf::from(p), s.parse().unwrap_or(1.0)),
                        _ => (PathBuf::from(l), 1.0),
                    })
                    .collect(),
            };
            let mut options = Options {
                prompt: a.prompt,
                negative: a.negative,
                width: a.width,
                height: a.height,
                steps: a.steps,
                cfg: a.cfg,
                guidance: a.guidance,
                sampler: a.sampler,
                schedule: a.schedule,
                seed: a.seed,
                init: a.init.map(std::fs::read).transpose()?,
                mask: a.mask.map(std::fs::read).transpose()?,
                strength: a.strength,
                v_prediction: a.v_prediction.then_some(true),
                clip_skip: a.clip_skip,
                shift: a.shift,
                frames: a.frames,
                fps: a.fps,
                last: a.last.map(std::fs::read).transpose()?,
                ..Default::default()
            };
            if let Some(n) = a.noise {
                options.noise =
                    Some(std::fs::read(n)?.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect());
            }
            if let Some(t) = a.tweaks {
                options.tweaks = serde_json::from_slice(&std::fs::read(t)?)?;
            }
            if !a.looks.is_empty() {
                options = presets::apply(&options, &a.looks)?;
            }
            if inspect(&files.model)? == Part::Model(Family::Wan) {
                let (video, report) = generate_video(&files, &options, &Printer)?;
                std::fs::create_dir_all(&a.out)?;
                for (i, f) in video.frames.into_iter().enumerate() {
                    let picture = image::RgbImage::from_raw(video.width as u32, video.height as u32, f)
                        .context("a frame has the wrong size")?;
                    picture.save(a.out.join(format!("frame-{i:04}.png")))?;
                }
                println!("{}", serde_json::to_string(&report)?);
                return Ok(());
            }
            let (png, report) = generate(&files, &options, &Printer)?;
            std::fs::write(&a.out, png)?;
            println!("{}", serde_json::to_string(&report)?);
            Ok(())
        }
    }
}
