//! Training: adapters on existing models, new models from nothing, distillation from a teacher, schedules, checkpoints
//! and export.

pub use cascade_train::data;
pub mod distill;
pub use cascade_train::device;
pub use cascade_train::gemm;
pub use cascade_train::grad;
pub use cascade_train::moe;
pub use cascade_train::net;
pub use cascade_train::optim;
pub use cascade_train::scan;
pub use cascade_train::vocab;
pub mod agent;
pub mod bases;

use crate::engine::gguf::{Gguf, Value};
use crate::engine::model::LoadedModel;
use crate::engine::recipe::{Act, Gating};
use crate::engine::writer::Writer;
use anyhow::{Context, Result, bail, ensure};
use grad::{Graph, Param, RopeStyle};
use moe::{Experts, Mat};
use net::{Attention, Block, Conv, Ffn, Linear, Lora, Mixer, Moe, Net, Norm, Qkv, Rope, Scale, W};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Schedule {
    pub learning_rate: f32,
    pub weight_decay: f32,
    pub epochs: usize,
    pub max_len: usize,
    pub accumulate: usize,
    pub warmup: usize,
    pub seed: u64,
    pub save_every: usize,
    /// Softening of the teacher's and the student's distributions in logit distillation.
    pub distill_temperature: f32,
    /// Share of the loss that follows the teacher's distribution (the rest follows its text).
    pub distill_alpha: f32,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            learning_rate: 2e-4,
            weight_decay: 0.0,
            epochs: 1,
            max_len: 256,
            accumulate: 4,
            warmup: 10,
            seed: 42,
            save_every: 0,
            distill_temperature: 2.0,
            distill_alpha: 0.5,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoraJob {
    pub model: PathBuf,
    pub data: PathBuf,
    pub output: PathBuf,
    #[serde(default = "default_rank")]
    pub rank: usize,
    #[serde(default = "default_alpha")]
    pub alpha: f32,
    #[serde(default = "default_targets")]
    pub targets: Vec<String>,
    #[serde(default)]
    pub schedule: Schedule,
    /// Which adapter trains: Cascade's own (the default) or classic LoRA.
    #[serde(default)]
    pub method: AdapterMethod,
}

/// The adapters trained on a frozen, possibly quantized model. The adapter and its arithmetic live in their own
/// separate crate (`adapter/`); the frozen weights stay in their quantized form, so memory stays as low as QLoRA's.
pub use cascade_adapter::{B_RATE as CASCADE_B_RATE, Method as AdapterMethod};

fn default_rank() -> usize {
    8
}

fn default_alpha() -> f32 {
    16.0
}

impl LoraJob {
    pub fn default_targets() -> Vec<String> {
        default_targets()
    }
}

fn default_targets() -> Vec<String> {
    [
        "attn_q",
        "attn_k",
        "attn_v",
        "attn_qkv",
        "attn_output",
        "attn_q_a",
        "attn_q_b",
        "attn_kv_a_mqa",
        "attn_kv_b",
        "ssm_in",
        "ssm_out",
        "shortconv.in_proj",
        "shortconv.out_proj",
    ]
    .map(String::from)
    .to_vec()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mixing {
    #[default]
    Attention,
    Sliding,
    Conv,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LayerSpec {
    pub mixer: Mixing,
    pub rope: bool,
    pub heads: usize,
    pub heads_kv: usize,
    pub feed_forward: usize,
    pub moe: bool,
}

impl Default for LayerSpec {
    fn default() -> Self {
        Self { mixer: Mixing::Attention, rope: true, heads: 0, heads_kv: 0, feed_forward: 0, moe: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Blueprint {
    pub name: String,
    pub width: usize,
    pub layers: usize,
    pub heads: usize,
    pub heads_kv: usize,
    pub feed_forward: usize,
    pub context: usize,
    pub rope_base: f32,
    pub eps: f32,
    pub qk_norm: bool,
    pub tie_embeddings: bool,
    pub act: String,
    pub window: usize,
    pub conv_kernel: usize,
    pub experts: usize,
    pub experts_used: usize,
    /// Multi-head latent attention (DeepSeek style) in every attention layer when above zero: keys and values pass
    /// through a shared latent of this width, which is all the attention cache keeps.
    pub mla_rank: usize,
    /// Rotary dimensions of an MLA head, on top of its `width / heads` plain dimensions.
    pub mla_rope: usize,
    /// Train a multi-token prediction head after the last layer; the engine drafts tokens with it.
    pub mtp: bool,
    /// Share of the multi-token prediction head's loss in the total.
    pub mtp_weight: f32,
    pub layout: Vec<LayerSpec>,
}

impl Default for Blueprint {
    fn default() -> Self {
        Self {
            name: "my-model".into(),
            width: 256,
            layers: 4,
            heads: 4,
            heads_kv: 4,
            feed_forward: 688,
            context: 512,
            rope_base: 10000.0,
            eps: 1e-5,
            qk_norm: false,
            tie_embeddings: false,
            act: "silu".into(),
            window: 0,
            conv_kernel: 3,
            experts: 0,
            experts_used: 2,
            mla_rank: 0,
            mla_rope: 0,
            mtp: false,
            mtp_weight: 0.3,
            layout: Vec::new(),
        }
    }
}

/// The text model shapes training starts from. Each is a [`Blueprint`] that can still be changed field by field.
pub const PRESETS: &[(&str, &str)] = &[
    ("dense", "Dense transformer: grouped-query attention and SwiGLU in every layer (Llama, Qwen)"),
    ("moe", "Mixture of experts: 8 experts, 2 used per token, in every layer (Mixtral, Qwen MoE)"),
    ("mla", "Multi-head latent attention: keys and values through a small shared latent (DeepSeek V2)"),
    ("mla-moe", "Latent attention with mixture-of-experts feed-forward layers (DeepSeek V3)"),
    (
        "hybrid",
        "Short convolutions and sliding-window attention, with full attention every fourth layer (LFM2, Gemma 3)",
    ),
    ("mtp", "Dense transformer with a multi-token prediction head for faster answers (DeepSeek V3, MiMo)"),
];

impl Blueprint {
    /// A preset by name from [`PRESETS`].
    pub fn preset(name: &str) -> Result<Self> {
        let mut b = Self { name: format!("my-{name}"), ..Self::default() };
        match name {
            "dense" => {}
            "moe" | "mla-moe" => {
                b.experts = 8;
                b.experts_used = 2;
                b.feed_forward = 256;
                b.layout = vec![LayerSpec { moe: true, ..LayerSpec::default() }; b.layers];
                if name == "mla-moe" {
                    b.mla_rank = 64;
                    b.mla_rope = 32;
                    b.mtp = true;
                }
            }
            "mla" => {
                b.mla_rank = 64;
                b.mla_rope = 32;
            }
            "hybrid" => {
                b.window = 128;
                b.layout = (0..b.layers)
                    .map(|il| LayerSpec {
                        mixer: if il % 4 == 3 {
                            Mixing::Attention
                        } else if il % 2 == 0 {
                            Mixing::Conv
                        } else {
                            Mixing::Sliding
                        },
                        ..LayerSpec::default()
                    })
                    .collect();
            }
            "mtp" => b.mtp = true,
            other => bail!(
                "unknown preset {other}; use one of {}",
                PRESETS.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
            ),
        }
        Ok(b)
    }

    /// Builds a blueprint with the architecture of a hub model, read from its `config.json` through `engine::hf::shape_of`,
    /// so every model type the engine opens from safetensors works. Heads, key-value ratio, feed-forward ratio,
    /// activation, RoPE base, experts and sliding window come from the model. A zero for `width`, `layers` or `context`
    /// keeps the model's own size. A smaller width keeps the head size and lowers the head count. Weights are not copied.
    pub fn from_config(config: &serde_json::Value, width: usize, layers: usize, context: usize) -> Result<Self> {
        let shape = crate::engine::hf::shape_of(config)?;
        let pick = |asked: usize, own: usize| if asked == 0 { own } else { asked };
        let (width, layers) = (pick(width, shape.embedding), pick(layers, shape.blocks));
        let ratio = shape.heads / shape.heads_kv;
        let mut heads = if width == shape.embedding { shape.heads } else { (width / shape.head_dim.max(1)).max(1) };
        let heads_kv = (heads / ratio).max(1);
        heads -= heads % heads_kv;
        let width = width.next_multiple_of(2 * heads);
        let feed_forward = (width * shape.feed_forward / shape.embedding).next_multiple_of(8);
        let window = shape.sliding_window.unwrap_or(0);
        let moe = shape.experts > 0;
        let spec = LayerSpec {
            mixer: if window > 0 { Mixing::Sliding } else { Mixing::Attention },
            moe,
            ..LayerSpec::default()
        };
        ensure!(layers <= 128, "the blueprint can have at most 128 layers");
        Ok(Self {
            width,
            layers,
            heads,
            heads_kv,
            feed_forward,
            context: pick(context, shape.context.min(131072)),
            rope_base: shape.rope_base,
            eps: shape.eps,
            qk_norm: shape.arch.starts_with("qwen3"),
            tie_embeddings: shape.tied,
            act: config.get("hidden_act").and_then(serde_json::Value::as_str).unwrap_or("silu").into(),
            window,
            experts: shape.experts,
            experts_used: shape.experts_used.max(1),
            layout: if moe || window > 0 { vec![spec; layers] } else { Vec::new() },
            ..Self::default()
        })
    }
}

impl Blueprint {
    pub fn plan(&self) -> Vec<LayerSpec> {
        let base = if self.layout.is_empty() { vec![LayerSpec::default(); self.layers] } else { self.layout.clone() };
        base.into_iter()
            .map(|mut l| {
                if l.heads == 0 {
                    l.heads = self.heads;
                }
                if l.heads_kv == 0 {
                    l.heads_kv = self.heads_kv;
                }
                if l.feed_forward == 0 {
                    l.feed_forward = self.feed_forward;
                }
                l
            })
            .collect()
    }

    fn activation(&self) -> Result<Act> {
        Ok(match self.act.as_str() {
            "silu" | "swiglu" => Act::Silu,
            "gelu" | "geglu" => Act::Gelu,
            "relu2" | "relu_squared" => Act::ReluSquared,
            other => bail!("unknown activation {other}; use silu, gelu or relu2"),
        })
    }

    fn portable(&self, plan: &[LayerSpec]) -> bool {
        self.mla_rank == 0
            && !self.mtp
            && self.activation().ok() == Some(Act::Silu)
            && plan.iter().all(|l| {
                l.mixer == Mixing::Attention
                    && l.rope
                    && !l.moe
                    && l.heads == self.heads
                    && l.heads_kv == self.heads_kv
                    && l.feed_forward == self.feed_forward
            })
    }

    fn validate(&self, plan: &[LayerSpec]) -> Result<()> {
        ensure!(crate::skills::valid_name(&self.name), "the model name must be lowercase letters, digits, '-' or '_'");
        ensure!(
            (16..=8192).contains(&self.width)
                && (1..=128).contains(&plan.len())
                && (1..=128).contains(&self.heads)
                && self.width.is_multiple_of(self.heads)
                && (self.width / self.heads).is_multiple_of(2),
            "the blueprint shape is not valid: width must split evenly into an even head size and there must be 1 to 128 layers"
        );
        ensure!((16..=131072).contains(&self.context), "the context is out of range");
        self.activation()?;
        if self.mla_rank > 0 {
            ensure!((8..=4096).contains(&self.mla_rank), "the latent attention rank must be 8 to 4096");
            ensure!(
                self.mla_rope >= 2 && self.mla_rope.is_multiple_of(2) && self.mla_rope <= 256,
                "latent attention needs an even number of rotary dimensions, 2 to 256"
            );
            ensure!(
                plan.iter().all(|l| l.mixer != Mixing::Attention || l.heads_kv == l.heads),
                "latent attention layers use one key head per query head; leave heads_kv equal to heads"
            );
        }
        ensure!(
            !self.mtp || (0.0..=1.0).contains(&self.mtp_weight),
            "the multi-token prediction weight must be between 0 and 1"
        );
        ensure!(
            !self.mtp || plan.last().is_some_and(|l| l.mixer != Mixing::Conv),
            "the multi-token prediction head copies the last layer, which must use attention"
        );
        for (il, l) in plan.iter().enumerate() {
            ensure!((16..=65536).contains(&l.feed_forward), "layer {il} has a feed-forward size out of range");
            match l.mixer {
                Mixing::Conv => {
                    ensure!((2..=8).contains(&self.conv_kernel), "convolution layers need a kernel of 2 to 8")
                }
                Mixing::Attention | Mixing::Sliding => {
                    ensure!(
                        (1..=128).contains(&l.heads) && l.heads_kv > 0 && l.heads.is_multiple_of(l.heads_kv),
                        "layer {il} heads must split into key heads"
                    );
                    ensure!(
                        l.mixer != Mixing::Sliding || self.window > 0,
                        "layer {il} slides but the blueprint has no window"
                    );
                }
            }
            ensure!(
                !l.moe || ((2..=256).contains(&self.experts) && (1..=self.experts).contains(&self.experts_used)),
                "layer {il} uses experts but the blueprint needs 2 to 256 experts with at least one used"
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateJob {
    pub blueprint: Blueprint,
    /// A GGUF model, a Hugging Face folder or tokenizer.json, or empty (or `builtin`) to learn a vocabulary from the data.
    #[serde(default)]
    pub tokenizer: PathBuf,
    pub data: PathBuf,
    pub output: PathBuf,
    /// Vocabulary size when the vocabulary is learned from the data.
    #[serde(default)]
    pub vocab: usize,
    /// Extra text entries written into the model file.
    #[serde(default)]
    pub metadata: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub schedule: Schedule,
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub epoch: usize,
    pub step: usize,
    pub total: usize,
    pub loss: f32,
    pub grad_norm: f32,
    pub tokens_per_second: f32,
    pub trainable: usize,
    pub note: String,
}

pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub(crate) fn uniform(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub(crate) fn normal(&mut self, std: f32) -> f32 {
        let (a, b) = (self.uniform().max(1e-7), self.uniform());
        (-2.0 * a.ln()).sqrt() * (std::f32::consts::TAU * b).cos() * std
    }

    pub(crate) fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            items.swap(i, j);
        }
    }
}

pub(crate) fn validate_schedule(s: &Schedule) -> Result<()> {
    ensure!(
        s.learning_rate.is_finite() && s.learning_rate > 0.0 && s.learning_rate < 1.0,
        "the learning rate must be between 0 and 1"
    );
    ensure!((1..=1000).contains(&s.epochs), "epochs must be 1 to 1000");
    ensure!((8..=8192).contains(&s.max_len), "the sequence length must be 8 to 8192 tokens");
    ensure!((1..=1024).contains(&s.accumulate), "gradient accumulation must be 1 to 1024");
    ensure!(
        (0.5..=10.0).contains(&s.distill_temperature) && (0.0..=1.0).contains(&s.distill_alpha),
        "distillation needs a temperature of 0.5 to 10 and a teacher share of 0 to 1"
    );
    Ok(())
}

fn memory_budget() -> u64 {
    let available = crate::hardware::refresh().ram_available_bytes;
    (available as f64 * crate::engine::resources::memory_fraction()) as u64
}

fn run_sample<'a>(
    net: &Net<'a>,
    params: &[Param],
    sample: &data::Sample,
    schedule: &Schedule,
) -> Result<(f32, usize, u64)> {
    let mut graph = Graph::new();
    let loss = if let Some(weight) =
        net.mtp.as_ref().map(|m| m.weight).filter(|_| sample.soft.is_empty() && sample.ids.len() > 2)
    {
        let (logits, guesses) = net.forward_mtp(&mut graph, params, &sample.ids)?;
        let main = graph.cross_entropy(logits, &sample.targets);
        match guesses {
            Some(guesses) => {
                // Row t of the head guesses the token at t + 2, which is the main model's target at t + 1.
                let ahead = graph.cross_entropy(guesses, &sample.targets[1..]);
                let ahead = graph.scale(ahead, weight);
                graph.add(main, ahead)
            }
            None => main,
        }
    } else if sample.soft.is_empty() {
        let positions: Vec<u32> =
            sample.targets.iter().enumerate().filter(|(_, t)| t.is_some()).map(|(i, _)| i as u32).collect();
        if positions.is_empty() {
            let logits = net.forward(&mut graph, params, &sample.ids)?;
            graph.cross_entropy(logits, &sample.targets)
        } else {
            let targets: Vec<Option<u32>> = sample.targets.iter().copied().filter(Option::is_some).collect();
            let logits = net.forward_at(&mut graph, params, &sample.ids, Some(&positions))?;
            graph.cross_entropy(logits, &targets)
        }
    } else {
        let logits = net.forward(&mut graph, params, &sample.ids)?;
        graph.distill(logits, &sample.targets, &sample.soft, schedule.distill_temperature, schedule.distill_alpha)
    };
    let value = graph.value(loss)[0];
    ensure!(value.is_finite(), "the loss became invalid; lower the learning rate");
    let forward = graph.bytes() as u64;
    graph.backward(loss, params)?;
    Ok((value, sample.ids.len(), forward.max(graph.bytes() as u64)))
}

fn fit<'a>(
    net: &Net<'a>,
    params: &mut [Param],
    samples: &mut [data::Sample],
    schedule: &Schedule,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(Progress),
    mut save: impl FnMut(&[Param]) -> Result<()>,
) -> Result<()> {
    let mut rng = Rng(schedule.seed.max(1));
    let steps_per_epoch = samples.len().div_ceil(schedule.accumulate);
    let total = steps_per_epoch * schedule.epochs;
    let trainable = params.iter().map(|p| p.data.len()).sum();
    let mut optimizer = optim::AdamW::new(schedule.learning_rate, schedule.weight_decay);
    let mut step = 0usize;
    let mut smooth = f32::NAN;
    let threads = rayon::current_num_threads().max(1);
    let _gpu = device::begin();
    let mut budget = memory_budget();
    let mut peak = 0u64;
    for epoch in 0..schedule.epochs {
        rng.shuffle(samples);
        for batch in samples.chunks(schedule.accumulate) {
            let started = Instant::now();
            let mut loss_sum = 0.0f32;
            let mut tokens = 0usize;
            let mut done = 0usize;
            let mut widest = 1usize;
            while done < batch.len() {
                if cancel.load(Ordering::Relaxed) {
                    save(params)?;
                    bail!("training was stopped; the latest weights were saved");
                }
                let width = if peak == 0 {
                    1
                } else {
                    ((budget / peak.saturating_mul(2).max(1)) as usize).clamp(1, threads).min(batch.len() - done)
                };
                widest = widest.max(width);
                let shared: &[Param] = params;
                let group = &batch[done..done + width];
                let results: Vec<Result<(f32, usize, u64)>> = if width == 1 {
                    vec![run_sample(net, shared, &group[0], schedule)]
                } else {
                    group.par_iter().map(|sample| run_sample(net, shared, sample, schedule)).collect()
                };
                for result in results {
                    let (value, count, bytes) = result.with_context(|| format!("step {step} failed"))?;
                    loss_sum += value;
                    tokens += count;
                    peak = peak.max(bytes);
                }
                done += width;
            }
            if step.is_multiple_of(16) {
                budget = memory_budget();
            }
            let norm = optimizer.update(params, batch.len() as f32, optim::schedule(step, total, schedule.warmup));
            let loss = loss_sum / batch.len() as f32;
            smooth = if smooth.is_nan() { loss } else { 0.9 * smooth + 0.1 * loss };
            step += 1;
            report(Progress {
                epoch,
                step,
                total,
                loss: smooth,
                grad_norm: norm,
                tokens_per_second: tokens as f32 / started.elapsed().as_secs_f32().max(1e-6),
                trainable,
                note: [(widest > 1).then(|| format!("{widest} samples in parallel")), device::status()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(", "),
            });
            if schedule.save_every > 0 && step.is_multiple_of(schedule.save_every) {
                save(params)?;
            }
        }
    }
    save(params)
}

pub fn lora(job: &LoraJob, cancel: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<PathBuf> {
    lora_with(job, cancel, report, &mut |_, _| Ok(()))
}

/// Extra work on the tokenized samples before training (distillation attaches the teacher's
/// distributions here).
pub type Enrich<'e> = dyn FnMut(&LoadedModel, &mut [data::Sample]) -> Result<()> + 'e;

pub fn lora_with(
    job: &LoraJob,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(Progress),
    enrich: &mut Enrich<'_>,
) -> Result<PathBuf> {
    validate_schedule(&job.schedule)?;
    ensure!((1..=256).contains(&job.rank), "the adapter rank must be 1 to 256");
    ensure!(job.alpha.is_finite() && job.alpha > 0.0, "alpha must be a positive number");
    let model = LoadedModel::open(&job.model)?;
    let recipe = match &model.recipe {
        Some(recipe) => recipe.clone(),
        None => crate::engine::recipe::Recipe::from_gguf(&crate::engine::model::open_source(&job.model)?.0)?,
    };
    let mut net = net::from_model(&model, &recipe)?;
    let mut params: Vec<Param> = Vec::new();
    let mut rng = Rng(job.schedule.seed.max(1) ^ 0x9e37_79b9);
    let cascade = job.method.has_magnitude();
    let scale = job.method.scale(job.alpha, job.rank);
    let tag = job.method.tag();
    for linear in net.linears_mut() {
        if !job.targets.iter().any(|t| t == linear.kind()) {
            continue;
        }
        let W::Frozen(weight) = &linear.w else { continue };
        let (inputs, outputs) = (weight.row_length(), weight.rows());
        let bound = cascade_adapter::a_bound(inputs);
        let a: Vec<f32> = (0..job.rank * inputs).map(|_| (rng.uniform() * 2.0 - 1.0) * bound).collect();
        params.push(Param::new(&format!("{}.{tag}_a", linear.name), job.rank, inputs, a));
        let b = Param::new(&format!("{}.{tag}_b", linear.name), outputs, job.rank, vec![0.0; outputs * job.rank]);
        params.push(if cascade { b.tuned(job.method.b_rate(), true) } else { b });
        let (a, b) = (params.len() - 2, params.len() - 1);
        let magnitude = cascade.then(|| {
            params.push(
                Param::new(&format!("{}.cascade_m", linear.name), 1, outputs, vec![0.0; outputs]).tuned(1.0, false),
            );
            params.len() - 1
        });
        linear.lora = Some(Lora { a, b, scale, magnitude });
    }
    ensure!(!params.is_empty(), "none of the target layers {:?} exist in this model", job.targets);
    let format = data::Format {
        tokenizer: &model.tokenizer,
        template: model.chat_template,
        end: crate::engine::local::stops_for(&model).first().copied(),
    };
    let mut samples = data::load(&job.data, &format, job.schedule.max_len)?;
    enrich(&model, &mut samples)?;
    let output = job.output.clone();
    let arch = model.architecture_name.clone();
    let alpha = job.alpha;
    let save = |params: &[Param]| -> Result<()> {
        let mut writer = Writer::default();
        writer.set("general.architecture", Value::String(arch.clone()));
        writer.set("general.type", Value::String("adapter".into()));
        writer.set(
            "general.name",
            Value::String(output.file_stem().and_then(|s| s.to_str()).unwrap_or("adapter").into()),
        );
        writer.set("adapter.type", Value::String(tag.into()));
        writer.set(&format!("adapter.{tag}.alpha"), Value::F32(alpha));
        writer.set(&format!("adapter.{tag}.scale"), Value::F32(scale));
        for p in params {
            writer.add_f32(&p.name, &[p.cols as u64, p.rows as u64], &p.data)?;
        }
        writer.save(&output)
    };
    fit(&net, &mut params, &mut samples, &job.schedule, cancel, report, save)?;
    Ok(job.output.clone())
}

fn param(params: &mut Vec<Param>, name: &str, rows: usize, cols: usize, data: Vec<f32>) -> usize {
    params.push(Param::new(name, rows, cols, data));
    params.len() - 1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinetuneJob {
    /// A GGUF model or a Hugging Face folder to post-train.
    pub model: PathBuf,
    pub data: PathBuf,
    pub output: PathBuf,
    /// Which projections train (attn_q, attn_k, attn_v, attn_output, ffn_gate, ffn_up, ffn_down, ...); empty trains all.
    #[serde(default)]
    pub targets: Vec<String>,
    /// How the trained matrices are stored: f32, f16 or q8_0.
    #[serde(default = "default_store")]
    pub store: String,
    #[serde(default)]
    pub schedule: Schedule,
}

fn default_store() -> String {
    "f16".into()
}

/// Full fine-tuning (post-training) of a ready model: every chosen projection becomes trainable at full precision, and
/// the result is a complete model file with the trained matrices replaced. It needs about 16 bytes of memory per
/// trained weight (value, gradient and two optimizer moments); LoRA needs a small fraction of that.
pub fn finetune(job: &FinetuneJob, cancel: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<PathBuf> {
    finetune_with(job, cancel, report, &mut |_, _| Ok(()))
}

pub fn finetune_with(
    job: &FinetuneJob,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(Progress),
    enrich: &mut Enrich<'_>,
) -> Result<PathBuf> {
    use crate::engine::gguf::GgmlType;
    use crate::engine::writer::{Pending, Source};
    validate_schedule(&job.schedule)?;
    let store = match job.store.as_str() {
        "f32" => GgmlType::F32,
        "f16" => GgmlType::F16,
        "q8_0" => GgmlType::Q8_0,
        other => bail!("{other} is not a storage type; use f32, f16 or q8_0"),
    };
    ensure!(job.output != job.model, "the fine-tuned model must be written to a new file");
    let model = LoadedModel::open(&job.model)?;
    let (source, weights) = crate::engine::model::open_source(&job.model)?;
    let recipe = match &model.recipe {
        Some(recipe) => recipe.clone(),
        None => crate::engine::recipe::Recipe::from_gguf(&source)?,
    };
    let mut net = net::from_model(&model, &recipe)?;
    let mut params: Vec<Param> = Vec::new();
    let mut needed = 0u64;
    for linear in net.linears_mut() {
        if !job.targets.is_empty() && !job.targets.iter().any(|t| t == linear.kind()) {
            continue;
        }
        let W::Frozen(weight) = &linear.w else { continue };
        let (cols, rows) = (weight.row_length(), weight.rows());
        needed += (cols * rows) as u64 * 16;
        params.push(Param::new(&linear.name, rows, cols, weight.to_vec()?));
        linear.w = W::Param(params.len() - 1);
    }
    ensure!(!params.is_empty(), "none of the target layers {:?} exist in this model", job.targets);
    let budget = memory_budget();
    ensure!(
        needed <= budget,
        "training these layers needs about {} MB but about {} MB is available; choose fewer targets or use LoRA",
        needed >> 20,
        budget >> 20
    );
    let format = data::Format {
        tokenizer: &model.tokenizer,
        template: model.chat_template,
        end: crate::engine::local::stops_for(&model).first().copied(),
    };
    let mut samples = data::load(&job.data, &format, job.schedule.max_len)?;
    enrich(&model, &mut samples)?;
    let output = job.output.clone();
    let save = |params: &[Param]| -> Result<()> {
        let mut writer = Writer::default();
        for (k, v) in &source.metadata {
            writer.set(k, v.clone());
        }
        writer.set(
            "general.name",
            Value::String(output.file_stem().and_then(|s| s.to_str()).unwrap_or("finetuned").into()),
        );
        let trained: std::collections::HashMap<&str, &Param> = params.iter().map(|p| (p.name.as_str(), p)).collect();
        let mut names: Vec<&str> = weights.names().collect();
        names.sort();
        for name in names {
            let tensor = weights.get(name)?;
            match trained.get(name) {
                None => writer.add(Pending {
                    name: name.to_string(),
                    dimensions: tensor.dimensions.clone(),
                    kind: tensor.kind,
                    source: Source::Borrowed(tensor.bytes),
                }),
                Some(p) => {
                    let kind =
                        if store == GgmlType::Q8_0 && !p.cols.is_multiple_of(32) { GgmlType::F16 } else { store };
                    let mut bytes = Vec::new();
                    match kind {
                        GgmlType::F32 => bytes.extend(p.data.iter().flat_map(|v| v.to_le_bytes())),
                        GgmlType::F16 => bytes.extend(
                            p.data.iter().flat_map(|v| crate::engine::quant::f32_to_f16_bits(*v).to_le_bytes()),
                        ),
                        _ => crate::engine::quant::quantize_q8_0(&p.data, &mut bytes),
                    }
                    writer.add(Pending {
                        name: name.to_string(),
                        dimensions: tensor.dimensions.clone(),
                        kind,
                        source: Source::Owned(bytes),
                    });
                }
            }
        }
        writer.save(&output)
    };
    fit(&net, &mut params, &mut samples, &job.schedule, cancel, report, save)?;
    Ok(job.output.clone())
}

pub fn create(job: &CreateJob, cancel: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<PathBuf> {
    validate_schedule(&job.schedule)?;
    let b = &job.blueprint;
    let plan = b.plan();
    b.validate(&plan)?;
    let act = b.activation()?;
    let portable = b.portable(&plan);
    let arch = if !portable {
        "cascade"
    } else if b.qk_norm {
        "qwen3"
    } else {
        "llama"
    };
    let source = tokenizer_source(job)?;
    let tokenizer = crate::engine::tokenizer::Tokenizer::from_gguf(&source)?;
    let vocab = tokenizer.vocab_size();
    let width = b.width;
    let head = width / b.heads;
    let mut rng = Rng(job.schedule.seed.max(1));
    let mut params = Vec::new();
    let std = 0.02f32;
    let embedding =
        param(&mut params, "token_embd.weight", vocab, width, (0..vocab * width).map(|_| rng.normal(std)).collect());
    let mut blocks = Vec::with_capacity(plan.len());
    for (il, spec) in plan.iter().enumerate() {
        blocks.push(new_block(&mut params, &mut rng, b, spec, il, act)?);
    }
    // The multi-token prediction head: a copy of the last layer's shape as block `n`, fed by `eh_proj` with the next
    // token's embedding and the final hidden state side by side (the GGUF `nextn` layout the engine drafts with).
    let mtp = if b.mtp {
        let n = plan.len();
        let last = plan.last().context("the blueprint has no layers")?;
        let block = new_block(&mut params, &mut rng, b, last, n, act)?;
        let enorm = param(&mut params, &format!("blk.{n}.nextn.enorm.weight"), 1, width, vec![1.0; width]);
        let hnorm = param(&mut params, &format!("blk.{n}.nextn.hnorm.weight"), 1, width, vec![1.0; width]);
        let name = format!("blk.{n}.nextn.eh_proj.weight");
        let eh = param(&mut params, &name, width, 2 * width, (0..2 * width * width).map(|_| rng.normal(std)).collect());
        Some(net::MtpHead { block, enorm, hnorm, eh_proj: Linear::param(name, eh), weight: b.mtp_weight })
    } else {
        None
    };
    let output_norm = param(&mut params, "output_norm.weight", 1, width, vec![1.0; width]);
    let output = if b.tie_embeddings {
        embedding
    } else {
        param(&mut params, "output.weight", vocab, width, (0..vocab * width).map(|_| rng.normal(std)).collect())
    };
    let mut net = Net::new(W::Param(embedding), blocks, Norm::param(output_norm), W::Param(output), act, b.eps);
    net.rope = Some(if arch == "llama" { RopeStyle::Pairs } else { RopeStyle::Halves });
    net.mtp = mtp;
    let template = source.get("tokenizer.chat_template").and_then(Value::as_str).and_then(crate::engine::chat::detect);
    let end = ["<|im_end|>", "<|eot_id|>", "<end_of_turn>", "<|endoftext|>"]
        .iter()
        .find_map(|t| tokenizer.token_id(t))
        .or(tokenizer.eos());
    let format = data::Format { tokenizer: &tokenizer, template, end };
    let mut samples = data::load(&job.data, &format, job.schedule.max_len.min(b.context))?;
    let tokenizer_keys: Vec<(String, Value)> = source
        .metadata
        .iter()
        .filter(|(k, _)| k.starts_with("tokenizer."))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let output_path = job.output.clone();
    let blueprint = b.clone();
    let save = |params: &[Param]| -> Result<()> {
        let mut writer = Writer::default();
        let key = |name: &str| format!("{arch}.{name}");
        let count =
            |f: &dyn Fn(&LayerSpec) -> usize| Value::Array(plan.iter().map(|l| Value::U32(f(l) as u32)).collect());
        let flags = |f: &dyn Fn(&LayerSpec) -> bool| Value::Array(plan.iter().map(|l| Value::Bool(f(l))).collect());
        writer.set("general.architecture", Value::String(arch.into()));
        writer.set("general.name", Value::String(blueprint.name.clone()));
        // Models trained from nothing with the bases are the user's, under the Apache License 2.0 (harness/NOTICE.md).
        writer.set("general.license", Value::String("Apache-2.0".into()));
        let mtp = usize::from(blueprint.mtp);
        writer.set(&key("block_count"), Value::U32((plan.len() + mtp) as u32));
        writer.set(&key("context_length"), Value::U32(blueprint.context as u32));
        writer.set(&key("embedding_length"), Value::U32(width as u32));
        let mla = blueprint.mla_rank > 0;
        writer.set(&key("attention.key_length"), Value::U32((head + if mla { blueprint.mla_rope } else { 0 }) as u32));
        writer.set(&key("attention.value_length"), Value::U32(head as u32));
        writer.set(&key("rope.dimension_count"), Value::U32(if mla { blueprint.mla_rope } else { head } as u32));
        if mla {
            writer.set(&key("attention.kv_lora_rank"), Value::U32(blueprint.mla_rank as u32));
        }
        if mtp > 0 {
            writer.set(&key("nextn_predict_layers"), Value::U32(1));
        }
        writer.set(&key("rope.freq_base"), Value::F32(blueprint.rope_base));
        writer.set(&key("attention.layer_norm_rms_epsilon"), Value::F32(blueprint.eps));
        writer.set(&key("vocab_size"), Value::U32(vocab as u32));
        if portable {
            writer.set(&key("feed_forward_length"), Value::U32(blueprint.feed_forward as u32));
            writer.set(&key("attention.head_count"), Value::U32(blueprint.heads as u32));
            writer.set(&key("attention.head_count_kv"), Value::U32(blueprint.heads_kv as u32));
        } else {
            let conv = |l: &LayerSpec| l.mixer == Mixing::Conv;
            writer.set(&key("feed_forward_length"), count(&|l| l.feed_forward));
            writer.set(&key("attention.head_count"), count(&|l| if conv(l) { 0 } else { l.heads }));
            writer.set(&key("attention.head_count_kv"), count(&|l| if conv(l) { 0 } else { l.heads_kv }));
            writer.set(&key("activation"), Value::String(blueprint.act.clone()));
            writer.set(&key("rope.layers"), flags(&|l| l.rope));
            if plan.iter().any(|l| l.mixer == Mixing::Sliding) {
                writer.set(&key("attention.sliding_window"), Value::U32(blueprint.window as u32));
                writer.set(&key("attention.sliding_window_pattern"), flags(&|l| l.mixer == Mixing::Sliding));
            }
            if plan.iter().any(conv) {
                writer.set(&key("shortconv.l_cache"), Value::U32(blueprint.conv_kernel as u32));
            }
            if plan.iter().any(|l| l.moe) {
                writer.set(&key("expert_count"), Value::U32(blueprint.experts as u32));
                writer.set(&key("expert_used_count"), Value::U32(blueprint.experts_used as u32));
            }
        }
        for (k, value) in &tokenizer_keys {
            writer.set(k, value.clone());
        }
        for (k, value) in &job.metadata {
            writer.set(k, Value::String(value.clone()));
        }
        for p in params {
            let dims: Vec<u64> = if p.name.ends_with("_exps.weight") {
                let e = blueprint.experts.max(1) as u64;
                vec![p.cols as u64, p.rows as u64 / e, e]
            } else if p.rows == 1 {
                vec![p.cols as u64]
            } else {
                vec![p.cols as u64, p.rows as u64]
            };
            writer.add_f32(&p.name, &dims, &p.data)?;
        }
        if mla {
            // The latent's norm stays at one in training; the engine still expects its tensor.
            let ones = vec![1.0f32; blueprint.mla_rank];
            let attention = |l: &LayerSpec| l.mixer != Mixing::Conv;
            for il in (0..plan.len()).filter(|il| attention(&plan[*il])).chain((mtp > 0).then_some(plan.len())) {
                writer.add_f32(&format!("blk.{il}.attn_kv_a_norm.weight"), &[blueprint.mla_rank as u64], &ones)?;
            }
        }
        writer.save(&output_path)
    };
    fit(&net, &mut params, &mut samples, &job.schedule, cancel, report, save)?;
    Ok(job.output.clone())
}

/// One new, randomly initialised block of a blueprint; `il` names its tensors and its attention reads its own keys.
#[allow(clippy::too_many_arguments)]
fn new_block(
    params: &mut Vec<Param>,
    rng: &mut Rng,
    b: &Blueprint,
    spec: &LayerSpec,
    il: usize,
    act: Act,
) -> Result<Block<'static>> {
    let width = b.width;
    let head = width / b.heads;
    let std = 0.02f32;
    let deep = std / (2.0 * b.plan().len() as f32).sqrt();
    let mut normal = |n: usize, std: f32| -> Vec<f32> { (0..n).map(|_| rng.normal(std)).collect() };
    let p = format!("blk.{il}");
    let mut matrix = |params: &mut Vec<Param>, name: &str, rows: usize, cols: usize, scale: f32| -> Linear<'static> {
        let full = format!("{p}.{name}.weight");
        let id = param(params, &full, rows, cols, normal(rows * cols, scale));
        Linear::param(full, id)
    };
    let attn_norm = param(params, &format!("{p}.attn_norm.weight"), 1, width, vec![1.0; width]);
    let mixer = match spec.mixer {
        Mixing::Conv => {
            let input = matrix(params, "shortconv.in_proj", 3 * width, width, std);
            let kernel = matrix(params, "shortconv.conv", width, b.conv_kernel, 1.0 / b.conv_kernel as f32);
            let out = matrix(params, "shortconv.out_proj", width, width, deep);
            let W::Param(weight) = kernel.w else { bail!("the convolution kernel is not trainable") };
            Mixer::Conv(Conv { kernel: b.conv_kernel, input, weight: Scale::Param(weight), out })
        }
        Mixing::Attention | Mixing::Sliding if b.mla_rank > 0 => {
            // Latent attention: queries keep `head` plain and `mla_rope` rotary dimensions per head; keys and values
            // come from one latent of `mla_rank` plus a shared rotary key, the layout of DeepSeek V2 and V3.
            let (rank, rope) = (b.mla_rank, b.mla_rope);
            let head_k = head + rope;
            let q = matrix(params, "attn_q", spec.heads * head_k, width, std);
            let kv_a = matrix(params, "attn_kv_a_mqa", rank + rope, width, std);
            let kv = matrix(params, "attn_kv_b", spec.heads * (head + head), rank, std);
            let o = matrix(params, "attn_output", width, spec.heads * head, deep);
            Mixer::Mla(net::Mla {
                heads: spec.heads,
                head_k,
                head_v: head,
                kv_rank: rank,
                rope: Rope { dims: rope, base: b.rope_base, freq_scale: 1.0, factors: false },
                scale: 1.0 / (head_k as f32).sqrt(),
                window: (spec.mixer == Mixing::Sliding).then_some(b.window),
                chunked: false,
                q: net::MlaQuery::Full(q),
                kv_a,
                kv_norm: vec![1.0; rank],
                kv: net::MlaKv::Joint(kv),
                gate: None,
                o,
            })
        }
        Mixing::Attention | Mixing::Sliding => {
            let q = matrix(params, "attn_q", spec.heads * head, width, std);
            let k = matrix(params, "attn_k", spec.heads_kv * head, width, std);
            let v = matrix(params, "attn_v", spec.heads_kv * head, width, std);
            let o = matrix(params, "attn_output", width, spec.heads * head, deep);
            let (q_norm, k_norm) = if b.qk_norm {
                (
                    Some(Norm::param(param(params, &format!("{p}.attn_q_norm.weight"), 1, head, vec![1.0; head]))),
                    Some(Norm::param(param(params, &format!("{p}.attn_k_norm.weight"), 1, head, vec![1.0; head]))),
                )
            } else {
                (None, None)
            };
            Mixer::Attention(Attention {
                heads: spec.heads,
                heads_kv: spec.heads_kv,
                head_k: head,
                head_v: head,
                rope: Rope {
                    dims: if spec.rope { head } else { 0 },
                    base: b.rope_base,
                    freq_scale: 1.0,
                    factors: false,
                },
                scale: 1.0 / (head as f32).sqrt(),
                softcap: 0.0,
                window: (spec.mixer == Mixing::Sliding).then_some(b.window),
                chunked: false,
                qkv: Qkv::Split { q, k: Some(k), v: Some(v) },
                gated_query: false,
                q_norm,
                k_norm,
                sinks: None,
                o,
                kv_source: il,
            })
        }
    };
    let ffn_norm = param(params, &format!("{p}.ffn_norm.weight"), 1, width, vec![1.0; width]);
    let ff = spec.feed_forward;
    let ffn = if spec.moe {
        let e = b.experts;
        let router = param(params, &format!("{p}.ffn_gate_inp.weight"), e, width, normal(e * width, std));
        let gate = param(params, &format!("{p}.ffn_gate_exps.weight"), e * ff, width, normal(e * ff * width, std));
        let up = param(params, &format!("{p}.ffn_up_exps.weight"), e * ff, width, normal(e * ff * width, std));
        let down = param(params, &format!("{p}.ffn_down_exps.weight"), e * width, ff, normal(e * width * ff, deep));
        Ffn::Moe(Moe {
            experts: Experts {
                router: Mat::Param(router),
                router_bias: None,
                probs_bias: None,
                gate: Some(Mat::Param(gate)),
                up: Some(Mat::Param(up)),
                gate_up: None,
                down: Mat::Param(down),
                gate_bias: None,
                up_bias: None,
                down_bias: None,
                down_scale: None,
                count: e,
                used: b.experts_used,
                gating: Gating::Softmax,
                normalize: true,
                scale: 1.0,
                act,
                situ: (1.0, 0.0),
                groups: 0,
                group_used: 0,
                before: false,
                ff,
                width,
            },
            shared: None,
            switch: None,
            routed_down: None,
            routed_norm: None,
            routed_up: None,
        })
    } else {
        let gate = matrix(params, "ffn_gate", ff, width, std);
        let up = matrix(params, "ffn_up", ff, width, std);
        let down = matrix(params, "ffn_down", width, ff, deep);
        Ffn::Dense { gate: Some(gate), up, down, fused: false }
    };
    Ok(Block {
        attn_norm: Some(Norm::param(attn_norm)),
        mixer,
        attn_post: None,
        ffn_norm: Some(Norm::param(ffn_norm)),
        ffn,
        ffn_post: None,
        ple: None,
        out_scale: 1.0,
        res: None,
    })
}

pub const DEFAULT_VOCAB: usize = 4096;

pub(crate) fn metadata_only(keys: Vec<(String, Value)>) -> Gguf {
    Gguf {
        version: 3,
        alignment: crate::engine::gguf::DEFAULT_ALIGNMENT,
        metadata: keys.into_iter().collect(),
        tensors: Vec::new(),
        data_offset: 0,
        file_bytes: 0,
    }
}

fn tokenizer_source(job: &CreateJob) -> Result<Gguf> {
    let path = &job.tokenizer;
    if path.as_os_str().is_empty() || path.as_os_str() == "builtin" {
        let meta = std::fs::metadata(&job.data).with_context(|| format!("cannot read {}", job.data.display()))?;
        ensure!(meta.len() <= 512 << 20, "the dataset is larger than 512 MB");
        let text = std::fs::read_to_string(&job.data)?;
        let jsonl = job
            .data
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("jsonl") || e.eq_ignore_ascii_case("json"));
        let size = if job.vocab == 0 { DEFAULT_VOCAB } else { job.vocab };
        return Ok(metadata_only(vocab::learn(&vocab::texts_of(&text, jsonl), size)?));
    }
    let folder = if path.file_name().is_some_and(|n| n == "tokenizer.json") {
        path.parent().map(Path::to_path_buf)
    } else if path.is_dir() {
        Some(path.clone())
    } else {
        None
    };
    if let Some(dir) = folder {
        return Ok(metadata_only(crate::engine::hf::tokenizer_keys(&dir, 0, "")?));
    }
    let (_map, source) =
        Gguf::open(path).with_context(|| format!("cannot read the tokenizer from {}", path.display()))?;
    Ok(source)
}

pub fn merge(base: &Path, adapter: &Path, output: &Path, strength: f32) -> Result<PathBuf> {
    use crate::engine::gguf::GgmlType;
    use crate::engine::writer::{Pending, Source};
    ensure!(strength.is_finite() && (0.0..=4.0).contains(&strength), "the adapter strength must be between 0 and 4");
    ensure!(output != base, "the merged model must be written to a new file");
    let (model, base_weights) = crate::engine::model::open_source(base)?;
    let (adapter_map, lora) = Gguf::open(adapter)?;
    let tag = match lora.get("adapter.type").and_then(Value::as_str) {
        Some("cascade") => "cascade",
        Some("lora") => "lora",
        _ => bail!("{} is not a Cascade or LoRA adapter", adapter.display()),
    };
    ensure!(
        lora.architecture() == model.architecture(),
        "the adapter was trained for {} but the model is {}",
        lora.architecture().unwrap_or("?"),
        model.architecture().unwrap_or("?")
    );
    let alpha = lora.get(&format!("adapter.{tag}.alpha")).and_then(Value::as_f32).unwrap_or(0.0);
    let stored_scale = lora.get(&format!("adapter.{tag}.scale")).and_then(Value::as_f32);
    fn slice<'m>(
        g: &Gguf,
        map: &'m crate::engine::loader::MappedModel,
        name: &str,
    ) -> Option<(Vec<u64>, GgmlType, &'m [u8])> {
        let info = g.tensor(name)?;
        let start = (g.data_offset + info.offset) as usize;
        Some((info.dimensions.clone(), info.kind, map.as_slice().get(start..start + info.bytes as usize)?))
    }
    fn floats(kind: GgmlType, raw: &[u8], count: usize) -> Result<Vec<f32>> {
        let mut out = vec![0.0f32; count];
        crate::engine::quant::dequantize(kind, raw, &mut out)?;
        Ok(out)
    }
    let mut writer = Writer::default();
    for (key, value) in &model.metadata {
        writer.set(key, value.clone());
    }
    writer.set(
        "general.name",
        Value::String(format!(
            "{} + {}",
            model.name().unwrap_or("model"),
            adapter.file_stem().and_then(|s| s.to_str()).unwrap_or("adapter")
        )),
    );
    let mut merged = 0usize;
    for info in &model.tensors {
        let tensor = base_weights.get(&info.name)?;
        let (dims, kind, raw) = (tensor.dimensions.clone(), tensor.kind, tensor.bytes);
        let a = slice(&lora, &adapter_map, &format!("{}.{tag}_a", info.name));
        let b = slice(&lora, &adapter_map, &format!("{}.{tag}_b", info.name));
        let magnitude = slice(&lora, &adapter_map, &format!("{}.cascade_m", info.name));
        let (Some((a_dims, a_kind, a_raw)), Some((b_dims, b_kind, b_raw))) = (a, b) else {
            writer.add(Pending { name: info.name.clone(), dimensions: dims, kind, source: Source::Borrowed(raw) });
            continue;
        };
        let (inputs, outputs) = (dims[0] as usize, dims.iter().skip(1).product::<u64>() as usize);
        let rank = a_dims.get(1).copied().unwrap_or(0) as usize;
        ensure!(
            a_dims[0] as usize == inputs
                && b_dims.get(1).copied().unwrap_or(0) as usize == outputs
                && b_dims[0] as usize == rank
                && rank > 0,
            "adapter shapes for {} do not match the model",
            info.name
        );
        let scale = stored_scale.unwrap_or(if alpha > 0.0 { alpha / rank as f32 } else { 1.0 });
        if let Some((m_dims, _, _)) = &magnitude {
            ensure!(
                m_dims.iter().product::<u64>() as usize == outputs,
                "the adapter's magnitude for {} does not match the model",
                info.name
            );
        }
        let produce = move || -> Result<Vec<u8>> {
            use rayon::prelude::*;
            let a = floats(a_kind, a_raw, rank * inputs)?;
            let b = floats(b_kind, b_raw, outputs * rank)?;
            let m = match magnitude {
                Some((_, m_kind, m_raw)) => Some(floats(m_kind, m_raw, outputs)?),
                None => None,
            };
            let mut w = floats(kind, raw, inputs * outputs)?;
            // (1 + strength * m) W + strength * scale * B A, so strength 0 is the base model and 1 the trained one.
            w.par_chunks_mut(inputs)
                .enumerate()
                .for_each(|(o, row)| cascade_adapter::merge_row(row, o, &a, &b, m.as_deref(), rank, scale, strength));
            Ok(w.iter().flat_map(|v| crate::engine::quant::f32_to_f16_bits(*v).to_le_bytes()).collect())
        };
        writer.add(Pending {
            name: info.name.clone(),
            dimensions: dims,
            kind: GgmlType::F16,
            source: Source::Lazy((inputs * outputs * 2) as u64, Box::new(produce)),
        });
        merged += 1;
    }
    ensure!(merged > 0, "the adapter does not match any tensor of this model");
    writer.save(output)?;
    Ok(output.to_path_buf())
}

pub fn estimate(blueprint: &Blueprint, vocab: usize) -> usize {
    let b = blueprint;
    let w = b.width;
    let head = w / b.heads.max(1);
    let layers: usize = b
        .plan()
        .iter()
        .map(|l| {
            let mixer = match l.mixer {
                Mixing::Conv => 4 * w * w + w * b.conv_kernel,
                _ => w * head * (2 * l.heads + 2 * l.heads_kv) + if b.qk_norm { 2 * head } else { 0 },
            };
            let ffn = if l.moe { b.experts * w + 3 * b.experts * w * l.feed_forward } else { 3 * w * l.feed_forward };
            2 * w + mixer + ffn
        })
        .sum();
    let tables = if b.tie_embeddings { 1 } else { 2 };
    tables * vocab * w + w + layers
}

pub fn default_output(workspace: &Path, name: &str, adapter: bool) -> PathBuf {
    if adapter {
        workspace.join(".cascade").join("training").join(format!("{name}.adapter.gguf"))
    } else {
        crate::model::adapter::models_dir(workspace).join(format!("{name}.gguf"))
    }
}

pub fn apply(workspace: &Path, reference: &str, adapter: &Path, strength: f32) -> Result<String> {
    let id = reference.strip_prefix("local:").context("adapters apply to local models only")?;
    let found = crate::model::adapter::local_models(workspace)
        .into_iter()
        .find(|m| m.id == id)
        .with_context(|| format!("local model {id} is not installed"))?;
    let tag = adapter
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("adapter")
        .trim_end_matches(".lora")
        .trim_end_matches(".adapter")
        .to_string();
    let percent = (strength * 100.0).round() as u32;
    let name = format!("{id}+{tag}{}", if percent == 100 { String::new() } else { format!("@{percent}") });
    let clean: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '@' | '.') { c } else { '-' })
        .collect();
    let output = crate::model::adapter::models_dir(workspace).join(format!("{clean}.gguf"));
    let fresh = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    if !(output.is_file() && fresh(&output) >= fresh(adapter) && fresh(&output) >= fresh(&found.path)) {
        merge(&found.path, adapter, &output, strength)?;
    }
    let stem = output.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
    let model = crate::model::adapter::local_models(workspace)
        .into_iter()
        .find(|m| m.path == output || m.id == stem)
        .context("the merged model was written but is not listed among local models")?;
    Ok(format!("local:{}", model.id))
}
