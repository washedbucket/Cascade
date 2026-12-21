//! Training bases beyond text-only language models: classifiers and decision models, vision, audio and omni models
//! that answer in text, and flow-matching transformers that generate pictures, videos and 3D shapes. Each base trains
//! from nothing on this computer, saves one GGUF file (`general.architecture = cascade-<kind>`) and runs with
//! [`run`]. Dense, MoE, MLA, hybrid and MTP language models are [`super::Blueprint`] presets instead, because the
//! inference engine serves them.

pub mod classifier;
pub mod diffusion;
pub mod media;
pub mod multimodal;

use super::grad::{Graph, Heads, Param, Unary, V};
use super::{Progress, Rng, Schedule, optim};
use crate::engine::gguf::{Gguf, Value};
use crate::engine::tokenizer::Tokenizer;
use crate::engine::writer::Writer;
use anyhow::{Context, Result, bail, ensure};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// What a base learns to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Text or a row of numbers in, one label out: spam filters, intent detection, yes/no decisions.
    #[default]
    Classifier,
    /// A picture and a question in, text out.
    Vision,
    /// Speech or sound and a question in, text out.
    Audio,
    /// Pictures and sound together, text out.
    Omni,
    /// A prompt in, a picture out.
    Image,
    /// A prompt in, a short video out.
    Video,
    /// A prompt in, a 3D shape out.
    Shape,
}

/// Every base with its name and what it is for.
pub const KINDS: &[(Kind, &str, &str)] = &[
    (Kind::Classifier, "classifier", "Text or numbers in, a label out (decisions, intents, spam, sentiment)"),
    (Kind::Vision, "vision", "A picture and a question in, an answer out"),
    (Kind::Audio, "audio", "Speech or sound and a question in, an answer out"),
    (Kind::Omni, "omni", "Pictures and sound in one model, answers out"),
    (Kind::Image, "image", "Picture generation from a prompt (flow-matching transformer)"),
    (Kind::Video, "video", "Short video generation from a prompt (spatio-temporal flow transformer)"),
    (Kind::Shape, "shape", "3D shape generation from a prompt (voxel flow transformer)"),
];

impl Kind {
    pub fn name(self) -> &'static str {
        KINDS.iter().find(|(k, _, _)| *k == self).map(|(_, n, _)| *n).unwrap_or("classifier")
    }

    fn architecture(self) -> String {
        format!("cascade-{}", self.name())
    }
}

/// The shape of a base. Fields a kind does not use are ignored.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Spec {
    pub kind: Kind,
    pub name: String,
    /// Width of the main transformer.
    pub width: usize,
    pub layers: usize,
    pub heads: usize,
    pub feed_forward: usize,
    /// Width and depth of the picture and sound encoders of vision, audio and omni models.
    pub encoder_width: usize,
    pub encoder_layers: usize,
    /// Most text tokens per sample.
    pub context: usize,
    /// Pictures and video frames are cropped square and scaled to this many pixels a side.
    pub image_size: usize,
    /// Side of the square (or cube) each token covers.
    pub patch: usize,
    /// Frames of a generated or read video.
    pub frames: usize,
    /// Cells a side of a 3D shape's occupancy grid.
    pub voxels: usize,
    /// Seconds of sound an audio or omni model hears.
    pub audio_seconds: f32,
    /// Vocabulary size when the vocabulary is learned from the data.
    pub vocab: usize,
    /// Share of samples trained without their prompt, so generation can follow prompts more strongly (guidance).
    pub unconditional: f32,
}

impl Default for Spec {
    fn default() -> Self {
        Self {
            kind: Kind::Classifier,
            name: "my-base".into(),
            width: 128,
            layers: 4,
            heads: 4,
            feed_forward: 344,
            encoder_width: 128,
            encoder_layers: 2,
            context: 128,
            image_size: 32,
            patch: 4,
            frames: 8,
            voxels: 16,
            audio_seconds: 4.0,
            vocab: 2048,
            unconditional: 0.1,
        }
    }
}

impl Spec {
    /// A sensible starting shape for `kind`.
    pub fn for_kind(kind: Kind) -> Self {
        let mut s = Self { kind, name: format!("my-{}", kind.name()), ..Self::default() };
        match kind {
            Kind::Vision | Kind::Omni => s.image_size = 64,
            Kind::Video => s.patch = 8,
            _ => {}
        }
        s
    }

    fn validate(&self) -> Result<()> {
        ensure!(crate::skills::valid_name(&self.name), "the model name must be lowercase letters, digits, '-' or '_'");
        let shape = |w: usize, h: usize| (16..=4096).contains(&w) && (1..=64).contains(&h) && w.is_multiple_of(h);
        ensure!(
            shape(self.width, self.heads)
                && (1..=64).contains(&self.layers)
                && (16..=16384).contains(&self.feed_forward),
            "the width must split evenly into the heads, with 1 to 64 layers"
        );
        ensure!((8..=4096).contains(&self.context), "the context must be 8 to 4096 tokens");
        ensure!((0.0..0.9).contains(&self.unconditional), "the unconditional share must be below 0.9");
        match self.kind {
            Kind::Vision | Kind::Audio | Kind::Omni => ensure!(
                shape(self.encoder_width, self.heads) && (1..=32).contains(&self.encoder_layers),
                "the encoder width must split into the heads, with 1 to 32 layers"
            ),
            _ => {}
        }
        if matches!(self.kind, Kind::Vision | Kind::Omni | Kind::Image | Kind::Video) {
            ensure!(
                (8..=512).contains(&self.image_size)
                    && (2..=32).contains(&self.patch)
                    && self.image_size.is_multiple_of(self.patch),
                "the picture size must be 8 to 512 pixels and a multiple of the patch"
            );
        }
        if self.kind == Kind::Video {
            ensure!((2..=64).contains(&self.frames), "a video has 2 to 64 frames");
        }
        if self.kind == Kind::Shape {
            ensure!(
                (8..=64).contains(&self.voxels)
                    && (2..=8).contains(&self.patch)
                    && self.voxels.is_multiple_of(self.patch),
                "the grid must be 8 to 64 cells and a multiple of the patch"
            );
        }
        if matches!(self.kind, Kind::Audio | Kind::Omni) {
            ensure!((0.5..=30.0).contains(&self.audio_seconds), "an audio model hears 0.5 to 30 seconds");
        }
        Ok(())
    }
}

/// One training run of a base.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub spec: Spec,
    /// A JSONL file (one sample per line) or, for picture, video and shape generation, a folder of files.
    pub data: PathBuf,
    pub output: PathBuf,
    /// A GGUF model, a Hugging Face folder or tokenizer.json, or empty to learn a vocabulary from the data.
    #[serde(default)]
    pub tokenizer: PathBuf,
    #[serde(default)]
    pub schedule: Schedule,
}

/// Trains the base `job.spec.kind` describes and returns the saved model.
pub fn train(job: &Job, cancel: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<PathBuf> {
    job.spec.validate()?;
    super::validate_schedule(&job.schedule)?;
    match job.spec.kind {
        Kind::Classifier => classifier::train(job, cancel, report),
        Kind::Vision | Kind::Audio | Kind::Omni => multimodal::train(job, cancel, report),
        Kind::Image | Kind::Video | Kind::Shape => diffusion::train(job, cancel, report),
    }?;
    Ok(job.output.clone())
}

/// What to run a trained base on.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    /// The text to classify, the question to answer or the prompt to generate from.
    pub prompt: String,
    /// A row of numbers for a classifier trained on numbers (a JSON object or array).
    pub features: Option<serde_json::Value>,
    pub image: Option<PathBuf>,
    pub audio: Option<PathBuf>,
    /// Where a generated picture (.png), video (.gif or .mp4) or shape (.glb) goes.
    pub output: Option<PathBuf>,
    /// Most tokens of a text answer.
    pub max_tokens: usize,
    /// Integration steps of generation.
    pub steps: usize,
    /// How strongly generation follows the prompt (1 turns guidance off).
    pub guidance: f32,
    pub seed: u64,
}

/// What a trained base gave back.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Answer {
    pub text: Option<String>,
    /// Labels with their probabilities, most likely first.
    pub labels: Vec<(String, f32)>,
    pub file: Option<PathBuf>,
}

/// Runs a trained base.
pub fn run(model: &Path, request: &Request) -> Result<Answer> {
    let saved = Saved::open(model)?;
    match saved.spec.kind {
        Kind::Classifier => classifier::run(&saved, request),
        Kind::Vision | Kind::Audio | Kind::Omni => multimodal::run(&saved, request),
        Kind::Image | Kind::Video | Kind::Shape => diffusion::run(&saved, request),
    }
}

/// The shape of a trained base, read from its file.
pub fn info(model: &Path) -> Result<Spec> {
    Ok(Saved::open(model)?.spec)
}

/// ----- building blocks shared by the bases -----
/// Collects parameters with their initial values.
pub(crate) struct Builder<'r> {
    pub params: Vec<Param>,
    rng: &'r mut Rng,
}

impl<'r> Builder<'r> {
    pub fn new(rng: &'r mut Rng) -> Self {
        Self { params: Vec::new(), rng }
    }

    fn push(&mut self, name: &str, rows: usize, cols: usize, data: Vec<f32>) -> usize {
        self.params.push(Param::new(name, rows, cols, data));
        self.params.len() - 1
    }

    /// A `rows x cols` matrix drawn from a normal distribution.
    pub fn matrix(&mut self, name: &str, rows: usize, cols: usize, std: f32) -> usize {
        let data = (0..rows * cols).map(|_| self.rng.normal(std)).collect();
        self.push(name, rows, cols, data)
    }

    pub fn ones(&mut self, name: &str, n: usize) -> usize {
        self.push(name, 1, n, vec![1.0; n])
    }

    pub fn zeros(&mut self, name: &str, rows: usize, cols: usize) -> usize {
        self.push(name, rows, cols, vec![0.0; rows * cols])
    }
}

pub(crate) fn p(graph: &mut Graph<'_>, params: &[Param], id: usize) -> V {
    graph.param(id, &params[id])
}

/// `x Wᵀ`, with the bias added when there is one.
pub(crate) fn dense(graph: &mut Graph<'_>, params: &[Param], x: V, w: usize, bias: Option<usize>) -> V {
    let wv = p(graph, params, w);
    let y = graph.matmul(x, wv);
    match bias {
        Some(b) => {
            let bv = p(graph, params, b);
            graph.add_row(y, bv)
        }
        None => y,
    }
}

/// One pre-norm transformer layer: attention and a SwiGLU feed-forward network, each with its residual.
pub(crate) struct Layer {
    norm1: usize,
    q: usize,
    k: usize,
    v: usize,
    o: usize,
    norm2: usize,
    gate: usize,
    up: usize,
    down: usize,
}

/// A stack of transformer layers. A causal stack is a language model's; a bidirectional one is an encoder's or a
/// diffusion transformer's, where every token sees all the others. Positions come from learned tables the callers add.
pub(crate) struct Stack {
    layers: Vec<Layer>,
    heads: usize,
    width: usize,
    causal: bool,
    norm: usize,
}

impl Stack {
    pub fn new(
        b: &mut Builder<'_>,
        prefix: &str,
        width: usize,
        layers: usize,
        heads: usize,
        ff: usize,
        causal: bool,
    ) -> Self {
        let std = 0.02;
        let deep = std / (2.0 * layers as f32).sqrt();
        let layers = (0..layers)
            .map(|il| {
                let n = |s: &str| format!("{prefix}.{il}.{s}.weight");
                Layer {
                    norm1: b.ones(&n("attn_norm"), width),
                    q: b.matrix(&n("attn_q"), width, width, std),
                    k: b.matrix(&n("attn_k"), width, width, std),
                    v: b.matrix(&n("attn_v"), width, width, std),
                    o: b.matrix(&n("attn_output"), width, width, deep),
                    norm2: b.ones(&n("ffn_norm"), width),
                    gate: b.matrix(&n("ffn_gate"), ff, width, std),
                    up: b.matrix(&n("ffn_up"), ff, width, std),
                    down: b.matrix(&n("ffn_down"), width, ff, deep),
                }
            })
            .collect();
        let norm = b.ones(&format!("{prefix}.output_norm.weight"), width);
        Self { layers, heads, width, causal, norm }
    }

    /// Runs the layers over `x` (one row per token) and applies the final norm.
    pub fn forward(&self, graph: &mut Graph<'_>, params: &[Param], mut x: V) -> V {
        let dim = self.width / self.heads;
        let spec = Heads {
            heads: self.heads,
            heads_kv: self.heads,
            dim,
            value_dim: dim,
            scale: 1.0 / (dim as f32).sqrt(),
            softcap: 0.0,
            window: None,
            chunked: false,
            causal: self.causal,
        };
        for l in &self.layers {
            let w = p(graph, params, l.norm1);
            let h = graph.rms_norm(x, w, 1e-5);
            let q = dense(graph, params, h, l.q, None);
            let k = dense(graph, params, h, l.k, None);
            let v = dense(graph, params, h, l.v, None);
            let a = graph.attention(q, k, v, spec, None);
            let a = dense(graph, params, a, l.o, None);
            x = graph.add(x, a);
            let w = p(graph, params, l.norm2);
            let h = graph.rms_norm(x, w, 1e-5);
            let gate = dense(graph, params, h, l.gate, None);
            let up = dense(graph, params, h, l.up, None);
            let f = graph.silu_mul(gate, up);
            let f = dense(graph, params, f, l.down, None);
            x = graph.add(x, f);
        }
        let w = p(graph, params, self.norm);
        graph.rms_norm(x, w, 1e-5)
    }
}

/// The first `n` rows of a learned position table.
pub(crate) fn positions(graph: &mut Graph<'_>, params: &[Param], table: usize, n: usize) -> Result<V> {
    ensure!(n <= params[table].rows, "the input has {n} positions but the model has {}", params[table].rows);
    let t = p(graph, params, table);
    let ids: Vec<u32> = (0..n as u32).collect();
    Ok(graph.gather(t, &ids))
}

/// A fixed sinusoidal embedding of a time in [0, 1], as diffusion models feed their noise level.
pub(crate) fn timestep(t: f32, dims: usize) -> Vec<f32> {
    let half = dims / 2;
    let mut out = vec![0.0f32; dims];
    for i in 0..half {
        let freq = (-(10000f32).ln() * i as f32 / half as f32).exp();
        let angle = t * 1000.0 * freq;
        out[i] = angle.cos();
        out[half + i] = angle.sin();
    }
    out
}

/// A tokenizer for the base: the one at `source`, or one learned from `texts`.
pub(crate) fn tokenizer(source: &Path, texts: &[String], size: usize) -> Result<(Tokenizer, Vec<(String, Value)>)> {
    let keys: Vec<(String, Value)> = if source.as_os_str().is_empty() || source.as_os_str() == "builtin" {
        ensure!(!texts.is_empty(), "the data has no text to learn a vocabulary from");
        super::vocab::learn(texts, size)?
    } else if source.file_name().is_some_and(|n| n == "tokenizer.json") || source.is_dir() {
        let dir = if source.is_dir() {
            source.to_path_buf()
        } else {
            source.parent().context("the tokenizer has no folder")?.to_path_buf()
        };
        crate::engine::hf::tokenizer_keys(&dir, 0, "")?
    } else {
        let (_map, g) =
            Gguf::open(source).with_context(|| format!("cannot read the tokenizer from {}", source.display()))?;
        g.metadata.into_iter().filter(|(k, _)| k.starts_with("tokenizer.")).collect()
    };
    let tok = Tokenizer::from_gguf(&super::metadata_only(keys.clone()))?;
    Ok((tok, keys))
}

/// The lines of a JSONL file as objects, with the folder relative paths in them start from.
pub(crate) fn jsonl(path: &Path) -> Result<(Vec<serde_json::Map<String, serde_json::Value>>, PathBuf)> {
    let meta = std::fs::metadata(path).with_context(|| format!("cannot read {}", path.display()))?;
    ensure!(meta.is_file() && meta.len() <= 512 << 20, "the data must be a JSONL file of at most 512 MB");
    let text = std::fs::read_to_string(path)?;
    let mut rows = Vec::new();
    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let value: serde_json::Value =
            serde_json::from_str(line).with_context(|| format!("line {} is not JSON", n + 1))?;
        match value {
            serde_json::Value::Object(map) => rows.push(map),
            _ => bail!("line {} is not a JSON object", n + 1),
        }
    }
    ensure!(!rows.is_empty(), "the data has no samples");
    Ok((rows, path.parent().map(Path::to_path_buf).unwrap_or_default()))
}

/// A path from a sample, relative to the data file's folder unless absolute.
pub(crate) fn resolve(base: &Path, value: Option<&serde_json::Value>) -> Option<PathBuf> {
    let text = value?.as_str()?;
    let path = PathBuf::from(text);
    Some(if path.is_absolute() { path } else { base.join(path) })
}

/// Trains `params` on `samples`: `loss` builds one sample's graph (with a seed for any noise it draws), and `save`
/// writes the weights after each `save_every` steps and at the end.
pub(crate) fn fit<S: Sync>(
    params: &mut [Param],
    samples: &mut [S],
    schedule: &Schedule,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(Progress),
    loss: impl Fn(&mut Graph<'_>, &[Param], &S, u64) -> Result<V> + Sync,
    mut save: impl FnMut(&[Param]) -> Result<()>,
) -> Result<()> {
    ensure!(!samples.is_empty(), "the data has no usable samples");
    let mut rng = Rng(schedule.seed.max(1));
    let steps_per_epoch = samples.len().div_ceil(schedule.accumulate);
    let total = steps_per_epoch * schedule.epochs;
    let trainable = params.iter().map(|p| p.data.len()).sum();
    let mut optimizer = optim::AdamW::new(schedule.learning_rate, schedule.weight_decay);
    let mut step = 0usize;
    let mut smooth = f32::NAN;
    for epoch in 0..schedule.epochs {
        rng.shuffle(samples);
        for batch in samples.chunks(schedule.accumulate) {
            if cancel.load(Ordering::Relaxed) {
                save(params)?;
                bail!("training was stopped; the latest weights were saved");
            }
            let started = Instant::now();
            let base = rng.next();
            let shared: &[Param] = params;
            let results: Vec<Result<f32>> = batch
                .par_iter()
                .enumerate()
                .map(|(i, sample)| {
                    let mut graph = Graph::new();
                    let l =
                        loss(&mut graph, shared, sample, base ^ (i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15))?;
                    let value = graph.value(l)[0];
                    ensure!(value.is_finite(), "the loss became invalid; lower the learning rate");
                    graph.backward(l, shared)?;
                    Ok(value)
                })
                .collect();
            let mut sum = 0.0;
            for r in results {
                sum += r.with_context(|| format!("step {step} failed"))?;
            }
            let norm = optimizer.update(params, batch.len() as f32, optim::schedule(step, total, schedule.warmup));
            let value = sum / batch.len() as f32;
            smooth = if smooth.is_nan() { value } else { 0.9 * smooth + 0.1 * value };
            step += 1;
            report(Progress {
                epoch,
                step,
                total,
                loss: smooth,
                grad_norm: norm,
                tokens_per_second: batch.len() as f32 / started.elapsed().as_secs_f32().max(1e-6),
                trainable,
                note: "samples per second".into(),
            });
            if schedule.save_every > 0 && step.is_multiple_of(schedule.save_every) {
                save(params)?;
            }
        }
    }
    save(params)
}

/// ----- saving and loading -----
/// Writes a base: its spec, extra metadata (labels, tokenizer, statistics) and every parameter in single precision.
pub(crate) fn save(path: &Path, spec: &Spec, params: &[Param], extra: &[(String, Value)]) -> Result<()> {
    let mut writer = Writer::default();
    writer.set("general.architecture", Value::String(spec.kind.architecture()));
    writer.set("general.name", Value::String(spec.name.clone()));
    // The trained model is the user's, under the Apache License 2.0 (harness/NOTICE.md).
    writer.set("general.license", Value::String("Apache-2.0".into()));
    writer.set("cascade.base.spec", Value::String(serde_json::to_string(spec)?));
    for (k, v) in extra {
        writer.set(k, v.clone());
    }
    for p in params {
        let dims: Vec<u64> = if p.rows == 1 { vec![p.cols as u64] } else { vec![p.cols as u64, p.rows as u64] };
        writer.add_f32(&p.name, &dims, &p.data)?;
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    writer.save(path)
}

/// A trained base read back from its file.
pub(crate) struct Saved {
    pub spec: Spec,
    pub meta: Gguf,
    tensors: HashMap<String, Vec<f32>>,
}

impl Saved {
    pub fn open(path: &Path) -> Result<Self> {
        let (map, meta) = Gguf::open(path).with_context(|| format!("cannot read {}", path.display()))?;
        let arch = meta.architecture().unwrap_or("");
        ensure!(arch.starts_with("cascade-"), "{} is not a model trained from one of the bases", path.display());
        let spec: Spec = serde_json::from_str(
            meta.get("cascade.base.spec").and_then(Value::as_str).context("the model has no base description")?,
        )?;
        spec.validate()?;
        let mut tensors = HashMap::new();
        for info in &meta.tensors {
            let start = (meta.data_offset + info.offset) as usize;
            let raw =
                map.as_slice().get(start..start + info.bytes as usize).context("a tensor lies outside the file")?;
            let mut out = vec![0.0f32; info.elements() as usize];
            crate::engine::quant::dequantize(info.kind, raw, &mut out)?;
            tensors.insert(info.name.clone(), out);
        }
        Ok(Self { spec, meta, tensors })
    }

    /// Fills freshly built parameters with the saved values, checking every shape.
    pub fn fill(&self, params: &mut [Param]) -> Result<()> {
        for p in params.iter_mut() {
            let saved = self.tensors.get(&p.name).with_context(|| format!("the model has no tensor {}", p.name))?;
            ensure!(saved.len() == p.rows * p.cols, "tensor {} has the wrong size", p.name);
            p.values_mut().copy_from_slice(saved);
        }
        Ok(())
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        self.meta.get(key).and_then(Value::as_str)
    }

    pub fn tokenizer(&self) -> Result<Tokenizer> {
        Tokenizer::from_gguf(&self.meta)
    }
}

/// The text of `value` when it is a string, else nothing.
pub(crate) fn text_of(value: Option<&serde_json::Value>) -> String {
    value.and_then(serde_json::Value::as_str).unwrap_or("").to_string()
}

/// Logits to probabilities.
pub(crate) fn softmax(row: &[f32]) -> Vec<f32> {
    let peak = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let e: Vec<f32> = row.iter().map(|v| (v - peak).exp()).collect();
    let total: f32 = e.iter().sum();
    e.into_iter().map(|v| v / total).collect()
}

pub(crate) fn unary_gelu(graph: &mut Graph<'_>, x: V) -> V {
    graph.unary(x, Unary::Gelu)
}
