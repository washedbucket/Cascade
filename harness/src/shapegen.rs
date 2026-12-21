//! Pictures to 3D on this computer: TripoSR and Hunyuan3D 2 models downloaded on request, run in Cascade's own engine,
//! with progress and removal.

use crate::engine::gguf::GgmlType;
use crate::engine::model::Tensor;
use crate::studio;
use crate::train::gemm::{self, Source};
use anyhow::{Context, Result, bail, ensure};
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};
use memmap2::Mmap;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const WEIGHTS: &str = "model.fp16.safetensors";
const CONFIG: &str = "config.yaml";
const IMAGE_SIDE: usize = 518;
const PATCH: usize = 14;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];
const BOUND: f32 = 1.01;
const CHUNK: usize = 4096;

#[derive(Debug, Clone, Serialize)]
pub struct Variant {
    pub id: &'static str,
    pub name: &'static str,
    pub repo: &'static str,
    pub folder: &'static str,
    pub bytes: u64,
    pub note: &'static str,
}

pub const VARIANTS: &[Variant] = &[
    Variant {
        id: "triposr",
        name: "TripoSR",
        repo: "stabilityai/TripoSR",
        folder: "",
        bytes: 1_677_246_742,
        note: "fast colored shapes from one picture, about a minute on a processor",
    },
    Variant {
        id: "hunyuan3d-2mini",
        name: "Hunyuan3D 2 mini",
        repo: "tencent/Hunyuan3D-2mini",
        folder: "hunyuan3d-dit-v2-mini",
        bytes: 3_819_958_234,
        note: "0.6B shape model, the lightest choice",
    },
    Variant {
        id: "hunyuan3d-2mini-fast",
        name: "Hunyuan3D 2 mini fast",
        repo: "tencent/Hunyuan3D-2mini",
        folder: "hunyuan3d-dit-v2-mini-fast",
        bytes: 3_822_584_202,
        note: "guidance built in, about twice as fast",
    },
    Variant {
        id: "hunyuan3d-2",
        name: "Hunyuan3D 2",
        repo: "tencent/Hunyuan3D-2",
        folder: "hunyuan3d-dit-v2-0",
        bytes: 4_928_151_562,
        note: "1.1B shape model with finer detail",
    },
    Variant {
        id: "hunyuan3d-2-fast",
        name: "Hunyuan3D 2 fast",
        repo: "tencent/Hunyuan3D-2",
        folder: "hunyuan3d-dit-v2-0-fast",
        bytes: 4_930_777_530,
        note: "the larger model with guidance built in",
    },
];

pub fn variant(id: &str) -> Result<&'static Variant> {
    VARIANTS.iter().find(|v| v.id == id).with_context(|| format!("{id} is not a known 3D model"))
}

pub fn root(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("models3d")
}

pub fn folder(workspace: &Path, id: &str) -> Result<PathBuf> {
    Ok(root(workspace).join(variant(id)?.id))
}

#[derive(Debug, Clone, Serialize)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub bytes: u64,
    pub ready: bool,
}

pub fn installed(workspace: &Path) -> Vec<Installed> {
    VARIANTS
        .iter()
        .filter_map(|v| {
            let dir = root(workspace).join(v.id);
            let weights =
                [WEIGHTS, TRIPO_WEIGHTS, TRIPO_CHECKPOINT].iter().find_map(|f| std::fs::metadata(dir.join(f)).ok())?;
            Some(Installed {
                id: v.id.into(),
                name: v.name.into(),
                bytes: weights.len(),
                ready: dir.join(CONFIG).is_file(),
            })
        })
        .collect()
}

pub fn files(id: &str) -> Result<Vec<(String, &'static str)>> {
    let v = variant(id)?;
    if v.folder.is_empty() {
        return Ok(vec![(CONFIG.to_string(), CONFIG), (TRIPO_CHECKPOINT.to_string(), TRIPO_CHECKPOINT)]);
    }
    Ok(vec![(format!("{}/{CONFIG}", v.folder), CONFIG), (format!("{}/{WEIGHTS}", v.folder), WEIGHTS)])
}

pub fn remove(workspace: &Path, id: &str) -> Result<()> {
    let dir = folder(workspace, id)?;
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Options {
    #[serde(default = "steps")]
    pub steps: usize,
    #[serde(default = "guidance")]
    pub guidance: f32,
    #[serde(default = "resolution")]
    pub resolution: usize,
    #[serde(default)]
    pub seed: Option<u64>,
    #[serde(default = "faces")]
    pub faces: usize,
}

fn steps() -> usize {
    30
}
fn guidance() -> f32 {
    5.0
}
fn resolution() -> usize {
    256
}
fn faces() -> usize {
    40_000
}

impl Default for Options {
    fn default() -> Self {
        Self { steps: steps(), guidance: guidance(), resolution: resolution(), seed: None, faces: faces() }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub model: String,
    pub steps: usize,
    pub seed: u64,
    pub resolution: usize,
    pub triangles: usize,
    pub vertices: usize,
    pub seconds: f32,
    pub device: String,
}

pub trait Watch: Sync {
    fn stage(&self, name: &str, progress: u8);
    fn cancelled(&self) -> bool;
}

pub struct Quiet<'a>(pub &'a AtomicBool);

impl Watch for Quiet<'_> {
    fn stage(&self, _: &str, _: u8) {}
    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

struct Weights {
    map: Mmap,
    base: usize,
    entries: HashMap<String, (GgmlType, Vec<usize>, usize, usize)>,
}

impl Weights {
    fn open(path: &Path) -> Result<Self> {
        let file = std::fs::File::open(path)
            .with_context(|| format!("{} is missing; download the model again", path.display()))?;
        let map = unsafe { Mmap::map(&file)? };
        // Offsets are kept relative to the end of the header, as `tensor` reads them.
        let base = 8 + u64::from_le_bytes(map.get(..8).context("the weights file is empty")?.try_into()?) as usize;
        let mut entries = HashMap::new();
        for tensor in crate::engine::safetensors::parse(&map)?.tensors {
            let kind = match tensor.dtype.as_str() {
                "F16" => GgmlType::F16,
                "BF16" => GgmlType::Bf16,
                "F32" => GgmlType::F32,
                other => bail!("{} uses {other} values, which this engine does not read", tensor.name),
            };
            entries.insert(tensor.name, (kind, tensor.shape, tensor.start - base, tensor.end - base));
        }
        Ok(Self { map, base, entries })
    }

    fn tensor(&self, name: &str) -> Result<Tensor<'_>> {
        let (kind, shape, start, end) = self
            .entries
            .get(name)
            .with_context(|| format!("the weights have no {name}; this file is not a supported 3D model"))?;
        let cols = if shape.len() > 1 { shape[1..].iter().product() } else { shape.first().copied().unwrap_or(1) };
        let rows = if shape.len() > 1 { shape[0] } else { 1 };
        Ok(Tensor {
            kind: *kind,
            dimensions: vec![cols as u64, rows as u64],
            bytes: &self.map[self.base + start..self.base + end],
            scale: 1.0,
        })
    }

    fn vector(&self, name: &str) -> Result<Vec<f32>> {
        self.tensor(name)?.to_vec()
    }

    fn count(&self, prefix: &str) -> usize {
        self.entries
            .keys()
            .filter_map(|k| k.strip_prefix(prefix))
            .filter_map(|rest| rest.split('.').next()?.parse::<usize>().ok())
            .collect::<HashSet<_>>()
            .len()
    }
}

struct Linear<'a> {
    weight: Tensor<'a>,
    bias: Option<Vec<f32>>,
}

impl<'a> Linear<'a> {
    fn load(w: &'a Weights, name: &str) -> Result<Self> {
        let bias = format!("{name}.bias");
        Ok(Self {
            weight: w.tensor(&format!("{name}.weight"))?,
            bias: if w.entries.contains_key(&bias) { Some(w.vector(&bias)?) } else { None },
        })
    }

    fn rows(&self) -> usize {
        self.weight.rows()
    }

    fn apply(&self, x: &[f32], tokens: usize) -> Result<Vec<f32>> {
        let cols = self.weight.row_length();
        ensure!(x.len() == tokens * cols, "a layer got {} values instead of {tokens}x{cols}", x.len());
        let mut out = if crate::train::device::status().is_some() {
            gemm::forward(x, tokens, cols, Source::Quant(&self.weight))?
        } else {
            multiply(x, tokens, &self.weight)?
        };
        if let Some(bias) = &self.bias {
            let rows = bias.len();
            out.par_chunks_mut(rows).for_each(|row| row.iter_mut().zip(bias).for_each(|(o, b)| *o += b));
        }
        Ok(out)
    }
}

const ROW_TILE: usize = gemm::ROW_TILE;
const QUERY_BLOCK: usize = 64;
const TOKEN_TILE: usize = gemm::TOKEN_TILE;

fn widen_rows(w: &Tensor<'_>, first: usize, count: usize, out: &mut [f32]) -> Result<()> {
    let cols = w.row_length();
    let stride = w.row_bytes()?;
    let bytes = &w.bytes[first * stride..(first + count) * stride];
    match w.kind {
        GgmlType::F16 => {
            let bits: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes(*p)).collect();
            crate::engine::simd::widen(&bits, &mut out[..count * cols]);
        }
        GgmlType::Bf16 => {
            for (o, p) in out.iter_mut().zip(bytes.as_chunks::<2>().0) {
                *o = crate::engine::quant::bf16_to_f32(u16::from_le_bytes(*p));
            }
        }
        _ => {
            for (o, p) in out.iter_mut().zip(bytes.as_chunks::<4>().0) {
                *o = f32::from_le_bytes(*p);
            }
        }
    }
    Ok(())
}

fn multiply(x: &[f32], tokens: usize, w: &Tensor<'_>) -> Result<Vec<f32>> {
    let (rows, cols) = (w.rows(), w.row_length());
    let mut out = vec![0.0f32; tokens * rows];
    let target = gemm::Output(out.as_mut_ptr());
    let row_tiles = rows.div_ceil(ROW_TILE);
    // Widen each weight tile once for a run of token tiles (the decoder sends hundreds of thousands of points);
    // runs are split only as far as needed to keep every core busy.
    let token_tiles = tokens.div_ceil(TOKEN_TILE);
    let runs = rayon::current_num_threads().div_ceil(row_tiles).clamp(1, token_tiles.max(1));
    let per_run = token_tiles.div_ceil(runs);
    (0..row_tiles * runs).into_par_iter().try_for_each(|task| -> Result<()> {
        let (rt, run) = (task / runs, task % runs);
        let r0 = rt * ROW_TILE;
        let rc = ROW_TILE.min(rows - r0);
        if run * per_run >= token_tiles {
            return Ok(());
        }
        let mut weights = vec![0.0f32; rc * cols];
        widen_rows(w, r0, rc, &mut weights)?;
        for tt in run * per_run..((run + 1) * per_run).min(token_tiles) {
            let t0 = tt * TOKEN_TILE;
            let tc = TOKEN_TILE.min(tokens - t0);
            let base = &target;
            let write = |t: usize, r: usize, v: f32| unsafe { *base.0.add((t0 + t) * rows + r0 + r) = v };
            gemm::tile(&x[t0 * cols..(t0 + tc) * cols], tc, &weights, rc, cols, &write);
        }
        Ok(())
    })?;
    Ok(out)
}

struct Norm {
    weight: Option<Vec<f32>>,
    bias: Option<Vec<f32>>,
    eps: f32,
}

impl Norm {
    fn plain(eps: f32) -> Self {
        Self { weight: None, bias: None, eps }
    }

    fn load(w: &Weights, name: &str, eps: f32) -> Result<Self> {
        Ok(Self {
            weight: Some(w.vector(&format!("{name}.weight"))?),
            bias: Some(w.vector(&format!("{name}.bias"))?),
            eps,
        })
    }

    fn apply(&self, x: &[f32], width: usize) -> Vec<f32> {
        let mut out = x.to_vec();
        out.par_chunks_mut(width).for_each(|row| self.row(row));
        out
    }

    fn row(&self, row: &mut [f32]) {
        let n = row.len() as f32;
        let mean = row.iter().sum::<f32>() / n;
        let var = row.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n;
        let inv = 1.0 / (var + self.eps).sqrt();
        for (i, v) in row.iter_mut().enumerate() {
            *v = (*v - mean) * inv * self.weight.as_ref().map_or(1.0, |w| w[i])
                + self.bias.as_ref().map_or(0.0, |b| b[i]);
        }
    }

    fn heads(&self, x: &mut [f32], dim: usize) {
        x.par_chunks_mut(dim).for_each(|head| self.row(head));
    }
}

fn rms_heads(x: &mut [f32], scale: &[f32]) {
    let dim = scale.len();
    x.par_chunks_mut(dim).for_each(|head| {
        let mean = head.iter().map(|v| v * v).sum::<f32>() / dim as f32;
        let inv = 1.0 / (mean + 1e-6).sqrt();
        head.iter_mut().zip(scale).for_each(|(v, s)| *v = *v * inv * s);
    });
}

fn gelu_tanh(x: f32) -> f32 {
    0.5 * x * (1.0 + (0.797_884_6 * (x + 0.044_715 * x * x * x)).tanh())
}

fn gelu_exact(x: f32) -> f32 {
    0.5 * x * (1.0 + crate::vision::encoder::erf(x as f64 / std::f64::consts::SQRT_2) as f32)
}

fn silu(x: f32) -> f32 {
    x / (1.0 + (-x).exp())
}

fn heads_major(x: &[f32], rows: usize, heads: usize, dim: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; x.len()];
    out.par_chunks_mut(rows * dim).enumerate().for_each(|(h, block)| {
        for r in 0..rows {
            block[r * dim..(r + 1) * dim]
                .copy_from_slice(&x[r * heads * dim + h * dim..r * heads * dim + (h + 1) * dim]);
        }
    });
    out
}

struct Keys {
    k: Vec<f32>,
    /// Values per head transposed to (dim, rows), so weighting them is a matrix product too.
    vt: Vec<f32>,
    rows: usize,
}

impl Keys {
    fn new(k: &[f32], v: &[f32], rows: usize, heads: usize, dim: usize) -> Self {
        let v = heads_major(v, rows, heads, dim);
        let mut vt = vec![0.0f32; v.len()];
        vt.par_chunks_mut(rows * dim).zip(v.par_chunks(rows * dim)).for_each(|(t, h)| {
            for j in 0..rows {
                for d in 0..dim {
                    t[d * rows + j] = h[j * dim + d];
                }
            }
        });
        Self { k: heads_major(k, rows, heads, dim), vt, rows }
    }
}

fn attend(q: &[f32], rows: usize, keys: &Keys, heads: usize, dim: usize) -> Vec<f32> {
    let width = heads * dim;
    let scale = 1.0 / (dim as f32).sqrt();
    let keys_count = keys.rows;
    let mut out = vec![0.0f32; rows * width];
    out.par_chunks_mut(width * QUERY_BLOCK).enumerate().for_each(|(block, target)| {
        let count = target.len() / width;
        let first = block * QUERY_BLOCK;
        let mut qh = vec![0.0f32; count * dim];
        for h in 0..heads {
            let kh = &keys.k[h * keys_count * dim..(h + 1) * keys_count * dim];
            let vt = &keys.vt[h * keys_count * dim..(h + 1) * keys_count * dim];
            for i in 0..count {
                let at = (first + i) * width + h * dim;
                qh[i * dim..(i + 1) * dim].copy_from_slice(&q[at..at + dim]);
            }
            // Scores and the weighted values both go through the tiled kernel rather than one dot per pair.
            let mut scores = gemm::dense(&qh, count, kh, keys_count, dim);
            for row in scores.chunks_mut(keys_count) {
                let top = row.iter().copied().fold(f32::MIN, f32::max);
                let mut total = 0.0;
                for s in row.iter_mut() {
                    *s = ((*s - top) * scale).exp();
                    total += *s;
                }
                let inv = 1.0 / total;
                row.iter_mut().for_each(|s| *s *= inv);
            }
            let mixed = gemm::dense(&scores, count, vt, dim, keys_count);
            for i in 0..count {
                target[i * width + h * dim..i * width + (h + 1) * dim].copy_from_slice(&mixed[i * dim..(i + 1) * dim]);
            }
        }
    });
    out
}

fn split_columns(x: &[f32], rows: usize, widths: &[usize]) -> Vec<Vec<f32>> {
    let total: usize = widths.iter().sum();
    let mut parts: Vec<Vec<f32>> = widths.iter().map(|w| Vec::with_capacity(rows * w)).collect();
    for r in 0..rows {
        let mut at = r * total;
        for (part, w) in parts.iter_mut().zip(widths) {
            part.extend_from_slice(&x[at..at + w]);
            at += w;
        }
    }
    parts
}

fn split_interleaved(x: &[f32], rows: usize, heads: usize, dim: usize, parts: usize) -> Vec<Vec<f32>> {
    let mut out: Vec<Vec<f32>> = (0..parts).map(|_| Vec::with_capacity(rows * heads * dim)).collect();
    for r in 0..rows {
        for h in 0..heads {
            let at = r * heads * dim * parts + h * dim * parts;
            for (p, part) in out.iter_mut().enumerate() {
                part.extend_from_slice(&x[at + p * dim..at + (p + 1) * dim]);
            }
        }
    }
    out
}

fn add_scaled(target: &mut [f32], scale: &[f32], value: &[f32]) {
    let width = scale.len();
    target.par_chunks_mut(width).zip(value.par_chunks(width)).for_each(|(t, v)| {
        for i in 0..width {
            t[i] += scale[i] * v[i];
        }
    });
}

fn modulate(x: &[f32], width: usize, shift: &[f32], scale: &[f32]) -> Vec<f32> {
    let mut out = Norm::plain(1e-6).apply(x, width);
    out.par_chunks_mut(width).for_each(|row| {
        for i in 0..width {
            row[i] = row[i] * (1.0 + scale[i]) + shift[i];
        }
    });
    out
}

fn add_into(target: &mut [f32], value: &[f32]) {
    target.par_iter_mut().zip(value.par_iter()).for_each(|(t, v)| *t += v);
}

fn map(values: &mut [f32], f: fn(f32) -> f32) {
    values.par_iter_mut().for_each(|v| *v = f(*v));
}

struct DinoLayer<'a> {
    norm1: Norm,
    query: Linear<'a>,
    key: Linear<'a>,
    value: Linear<'a>,
    output: Linear<'a>,
    scale1: Vec<f32>,
    norm2: Norm,
    inner: Linear<'a>,
    outer: Linear<'a>,
    scale2: Vec<f32>,
}

struct Dino<'a> {
    patch: Linear<'a>,
    cls: Vec<f32>,
    position: Vec<f32>,
    layers: Vec<DinoLayer<'a>>,
    norm: Norm,
    width: usize,
    heads: usize,
}

impl<'a> Dino<'a> {
    fn load(w: &'a Weights, heads: usize) -> Result<Self> {
        let p = "conditioner.main_image_encoder.model.";
        let count = w.count(&format!("{p}encoder.layer."));
        ensure!(count > 0, "the weights have no image encoder");
        let mut layers = Vec::with_capacity(count);
        for i in 0..count {
            let l = format!("{p}encoder.layer.{i}.");
            layers.push(DinoLayer {
                norm1: Norm::load(w, &format!("{l}norm1"), 1e-6)?,
                query: Linear::load(w, &format!("{l}attention.attention.query"))?,
                key: Linear::load(w, &format!("{l}attention.attention.key"))?,
                value: Linear::load(w, &format!("{l}attention.attention.value"))?,
                output: Linear::load(w, &format!("{l}attention.output.dense"))?,
                scale1: w.vector(&format!("{l}layer_scale1.lambda1"))?,
                norm2: Norm::load(w, &format!("{l}norm2"), 1e-6)?,
                inner: Linear::load(w, &format!("{l}mlp.weights_in"))?,
                outer: Linear::load(w, &format!("{l}mlp.weights_out"))?,
                scale2: w.vector(&format!("{l}layer_scale2.lambda1"))?,
            });
        }
        let cls = w.vector(&format!("{p}embeddings.cls_token"))?;
        let width = cls.len();
        ensure!(width % heads == 0, "the image encoder width does not split into {heads} heads");
        Ok(Self {
            patch: Linear::load(w, &format!("{p}embeddings.patch_embeddings.projection"))?,
            cls,
            position: w.vector(&format!("{p}embeddings.position_embeddings"))?,
            layers,
            norm: Norm::load(w, &format!("{p}layernorm"), 1e-6)?,
            width,
            heads,
        })
    }

    fn encode(&self, pixels: &[f32], watch: &dyn Watch) -> Result<Vec<f32>> {
        let grid = IMAGE_SIDE / PATCH;
        let tokens = grid * grid + 1;
        let width = self.width;
        ensure!(self.position.len() == tokens * width, "the image encoder expects a different image size");
        let mut patches = vec![0.0f32; grid * grid * 3 * PATCH * PATCH];
        for py in 0..grid {
            for px in 0..grid {
                let at = (py * grid + px) * 3 * PATCH * PATCH;
                for c in 0..3 {
                    for ky in 0..PATCH {
                        for kx in 0..PATCH {
                            patches[at + (c * PATCH + ky) * PATCH + kx] =
                                pixels[(c * IMAGE_SIDE + py * PATCH + ky) * IMAGE_SIDE + px * PATCH + kx];
                        }
                    }
                }
            }
        }
        let embedded = self.patch.apply(&patches, grid * grid)?;
        let mut x = Vec::with_capacity(tokens * width);
        x.extend_from_slice(&self.cls);
        x.extend_from_slice(&embedded);
        x.iter_mut().zip(&self.position).for_each(|(v, p)| *v += p);
        let dim = width / self.heads;
        for (i, layer) in self.layers.iter().enumerate() {
            ensure!(!watch.cancelled(), "stopped");
            watch.stage("reading the picture", (i * 100 / self.layers.len()) as u8);
            let h = layer.norm1.apply(&x, width);
            let (q, k, v) =
                (layer.query.apply(&h, tokens)?, layer.key.apply(&h, tokens)?, layer.value.apply(&h, tokens)?);
            let attended = attend(&q, tokens, &Keys::new(&k, &v, tokens, self.heads, dim), self.heads, dim);
            add_scaled(&mut x, &layer.scale1, &layer.output.apply(&attended, tokens)?);
            let h = layer.norm2.apply(&x, width);
            let inner = layer.inner.apply(&h, tokens)?;
            let half = inner.len() / tokens / 2;
            let mut gated = vec![0.0f32; tokens * half];
            gated.par_chunks_mut(half).zip(inner.par_chunks(half * 2)).for_each(|(g, u)| {
                for j in 0..half {
                    g[j] = silu(u[j]) * u[half + j];
                }
            });
            add_scaled(&mut x, &layer.scale2, &layer.outer.apply(&gated, tokens)?);
        }
        Ok(self.norm.apply(&x, width))
    }
}

struct Stream<'a> {
    modulation: Linear<'a>,
    qkv: Linear<'a>,
    query_norm: Vec<f32>,
    key_norm: Vec<f32>,
    proj: Linear<'a>,
    up: Linear<'a>,
    down: Linear<'a>,
}

impl<'a> Stream<'a> {
    fn load(w: &'a Weights, p: &str, side: &str) -> Result<Self> {
        Ok(Self {
            modulation: Linear::load(w, &format!("{p}{side}_mod.lin"))?,
            qkv: Linear::load(w, &format!("{p}{side}_attn.qkv"))?,
            query_norm: w.vector(&format!("{p}{side}_attn.norm.query_norm.scale"))?,
            key_norm: w.vector(&format!("{p}{side}_attn.norm.key_norm.scale"))?,
            proj: Linear::load(w, &format!("{p}{side}_attn.proj"))?,
            up: Linear::load(w, &format!("{p}{side}_mlp.0"))?,
            down: Linear::load(w, &format!("{p}{side}_mlp.2"))?,
        })
    }
}

struct Single<'a> {
    modulation: Linear<'a>,
    first: Linear<'a>,
    second: Linear<'a>,
    query_norm: Vec<f32>,
    key_norm: Vec<f32>,
}

struct Dit<'a> {
    latent_in: Linear<'a>,
    time_in: (Linear<'a>, Linear<'a>),
    guidance_in: Option<(Linear<'a>, Linear<'a>)>,
    cond_in: Linear<'a>,
    doubles: Vec<(Stream<'a>, Stream<'a>)>,
    singles: Vec<Single<'a>>,
    final_modulation: Linear<'a>,
    final_linear: Linear<'a>,
    width: usize,
    heads: usize,
}

fn timestep_embedding(t: f32) -> Vec<f32> {
    let half = 128;
    let mut out = vec![0.0f32; 256];
    for i in 0..half {
        let freq = (-(1000f32.ln()) * i as f32 / half as f32).exp();
        let arg = t * 1000.0 * freq;
        out[i] = arg.cos();
        out[half + i] = arg.sin();
    }
    out
}

impl<'a> Dit<'a> {
    fn load(w: &'a Weights, heads: usize) -> Result<Self> {
        let doubles = (0..w.count("model.double_blocks.")).map(|i| {
            let p = format!("model.double_blocks.{i}.");
            Ok((Stream::load(w, &p, "img")?, Stream::load(w, &p, "txt")?))
        });
        let singles = (0..w.count("model.single_blocks.")).map(|i| {
            let p = format!("model.single_blocks.{i}.");
            Ok(Single {
                modulation: Linear::load(w, &format!("{p}modulation.lin"))?,
                first: Linear::load(w, &format!("{p}linear1"))?,
                second: Linear::load(w, &format!("{p}linear2"))?,
                query_norm: w.vector(&format!("{p}norm.query_norm.scale"))?,
                key_norm: w.vector(&format!("{p}norm.key_norm.scale"))?,
            })
        });
        let guidance_in = if w.entries.contains_key("model.guidance_in.in_layer.weight") {
            Some((Linear::load(w, "model.guidance_in.in_layer")?, Linear::load(w, "model.guidance_in.out_layer")?))
        } else {
            None
        };
        let latent_in = Linear::load(w, "model.latent_in")?;
        let width = latent_in.rows();
        Ok(Self {
            latent_in,
            time_in: (Linear::load(w, "model.time_in.in_layer")?, Linear::load(w, "model.time_in.out_layer")?),
            guidance_in,
            cond_in: Linear::load(w, "model.cond_in")?,
            doubles: doubles.collect::<Result<_>>()?,
            singles: singles.collect::<Result<_>>()?,
            final_modulation: Linear::load(w, "model.final_layer.adaLN_modulation.1")?,
            final_linear: Linear::load(w, "model.final_layer.linear")?,
            width,
            heads,
        })
    }

    fn vector(&self, t: f32, guidance: Option<f32>) -> Result<Vec<f32>> {
        let embed = |pair: &(Linear<'a>, Linear<'a>), value: f32| -> Result<Vec<f32>> {
            let mut h = pair.0.apply(&timestep_embedding(value), 1)?;
            map(&mut h, silu);
            pair.1.apply(&h, 1)
        };
        let mut vec = embed(&self.time_in, t)?;
        if let (Some(pair), Some(g)) = (&self.guidance_in, guidance) {
            vec.iter_mut().zip(embed(pair, g)?).for_each(|(v, e)| *v += e);
        }
        map(&mut vec, silu);
        Ok(vec)
    }

    fn qkv(&self, qkv: &[f32], rows: usize, query_norm: &[f32], key_norm: &[f32]) -> [Vec<f32>; 3] {
        let width = self.width;
        let mut parts = split_columns(qkv, rows, &[width, width, width]).into_iter();
        let (mut q, mut k, v) =
            (parts.next().unwrap_or_default(), parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        rms_heads(&mut q, query_norm);
        rms_heads(&mut k, key_norm);
        [q, k, v]
    }

    fn joint(&self, first: &[[Vec<f32>; 3]], lengths: &[usize], batch: usize) -> Vec<Vec<f32>> {
        let width = self.width;
        let dim = width / self.heads;
        let total: usize = lengths.iter().sum();
        let mut outputs: Vec<Vec<f32>> = lengths.iter().map(|l| Vec::with_capacity(batch * l * width)).collect();
        for b in 0..batch {
            let mut q = Vec::with_capacity(total * width);
            let mut k = Vec::with_capacity(total * width);
            let mut v = Vec::with_capacity(total * width);
            for (part, length) in first.iter().zip(lengths) {
                let range = b * length * width..(b + 1) * length * width;
                q.extend_from_slice(&part[0][range.clone()]);
                k.extend_from_slice(&part[1][range.clone()]);
                v.extend_from_slice(&part[2][range]);
            }
            let attended = attend(&q, total, &Keys::new(&k, &v, total, self.heads, dim), self.heads, dim);
            let mut at = 0;
            for (out, length) in outputs.iter_mut().zip(lengths) {
                out.extend_from_slice(&attended[at * width..(at + length) * width]);
                at += length;
            }
        }
        outputs
    }

    fn mlp(&self, stream: &Stream<'_>, x: &[f32], rows: usize) -> Result<Vec<f32>> {
        let mut h = stream.up.apply(x, rows)?;
        map(&mut h, gelu_tanh);
        stream.down.apply(&h, rows)
    }

    fn forward(
        &self,
        latents: &[f32],
        count: usize,
        cond: &[f32],
        context: usize,
        batch: usize,
        vec: &[f32],
    ) -> Result<Vec<f32>> {
        let width = self.width;
        let mut img = self.latent_in.apply(latents, batch * count)?;
        let mut txt = cond.to_vec();
        let (ir, tr) = (batch * count, batch * context);
        for (image, text) in &self.doubles {
            let im = image.modulation.apply(vec, 1)?;
            let tm = text.modulation.apply(vec, 1)?;
            let chunk = |m: &[f32], i: usize| m[i * width..(i + 1) * width].to_vec();
            let (is1, isc1, ig1, is2, isc2, ig2) =
                (chunk(&im, 0), chunk(&im, 1), chunk(&im, 2), chunk(&im, 3), chunk(&im, 4), chunk(&im, 5));
            let (ts1, tsc1, tg1, ts2, tsc2, tg2) =
                (chunk(&tm, 0), chunk(&tm, 1), chunk(&tm, 2), chunk(&tm, 3), chunk(&tm, 4), chunk(&tm, 5));
            let iq = self.qkv(
                &image.qkv.apply(&modulate(&img, width, &is1, &isc1), ir)?,
                ir,
                &image.query_norm,
                &image.key_norm,
            );
            let tq = self.qkv(
                &text.qkv.apply(&modulate(&txt, width, &ts1, &tsc1), tr)?,
                tr,
                &text.query_norm,
                &text.key_norm,
            );
            let mut outs = self.joint(&[tq, iq], &[context, count], batch).into_iter();
            let (t_att, i_att) = (outs.next().unwrap_or_default(), outs.next().unwrap_or_default());
            add_scaled(&mut img, &ig1, &image.proj.apply(&i_att, ir)?);
            let m = self.mlp(image, &modulate(&img, width, &is2, &isc2), ir)?;
            add_scaled(&mut img, &ig2, &m);
            add_scaled(&mut txt, &tg1, &text.proj.apply(&t_att, tr)?);
            let m = self.mlp(text, &modulate(&txt, width, &ts2, &tsc2), tr)?;
            add_scaled(&mut txt, &tg2, &m);
        }
        let length = context + count;
        let rows = batch * length;
        let mut x = Vec::with_capacity(rows * width);
        for b in 0..batch {
            x.extend_from_slice(&txt[b * context * width..(b + 1) * context * width]);
            x.extend_from_slice(&img[b * count * width..(b + 1) * count * width]);
        }
        for single in &self.singles {
            let m = single.modulation.apply(vec, 1)?;
            let (shift, scale, gate) = (&m[..width], &m[width..2 * width], &m[2 * width..3 * width]);
            let first = single.first.apply(&modulate(&x, width, shift, scale), rows)?;
            let hidden = first.len() / rows - 3 * width;
            let mut parts = split_columns(&first, rows, &[width, width, width, hidden]).into_iter();
            let (mut q, mut k, v, mut mlp) = (
                parts.next().unwrap_or_default(),
                parts.next().unwrap_or_default(),
                parts.next().unwrap_or_default(),
                parts.next().unwrap_or_default(),
            );
            rms_heads(&mut q, &single.query_norm);
            rms_heads(&mut k, &single.key_norm);
            let attended = self.joint(&[[q, k, v]], &[length], batch).pop().unwrap_or_default();
            map(&mut mlp, gelu_tanh);
            let mut joined = Vec::with_capacity(rows * (width + hidden));
            for r in 0..rows {
                joined.extend_from_slice(&attended[r * width..(r + 1) * width]);
                joined.extend_from_slice(&mlp[r * hidden..(r + 1) * hidden]);
            }
            add_scaled(&mut x, gate, &single.second.apply(&joined, rows)?);
        }
        let mut out = Vec::with_capacity(ir * width);
        for b in 0..batch {
            out.extend_from_slice(&x[(b * length + context) * width..(b + 1) * length * width]);
        }
        let m = self.final_modulation.apply(vec, 1)?;
        self.final_linear.apply(&modulate(&out, width, &m[..width], &m[width..2 * width]), ir)
    }
}

struct VaeBlock<'a> {
    ln1: Norm,
    qkv: Linear<'a>,
    query_norm: Norm,
    key_norm: Norm,
    proj: Linear<'a>,
    ln2: Norm,
    fc: Linear<'a>,
    out: Linear<'a>,
}

struct Geo<'a> {
    query_proj: Linear<'a>,
    ln1: Norm,
    ln2: Norm,
    ln3: Norm,
    q: Linear<'a>,
    kv: Linear<'a>,
    query_norm: Norm,
    key_norm: Norm,
    proj: Linear<'a>,
    fc: Linear<'a>,
    out: Linear<'a>,
    post: Norm,
    head: Linear<'a>,
}

struct Vae<'a> {
    post_kl: Linear<'a>,
    blocks: Vec<VaeBlock<'a>>,
    geo: Geo<'a>,
    width: usize,
    heads: usize,
}

impl<'a> Vae<'a> {
    fn load(w: &'a Weights, heads: usize) -> Result<Self> {
        let blocks = (0..w.count("vae.transformer.resblocks.")).map(|i| {
            let p = format!("vae.transformer.resblocks.{i}.");
            Ok(VaeBlock {
                ln1: Norm::load(w, &format!("{p}ln_1"), 1e-6)?,
                qkv: Linear::load(w, &format!("{p}attn.c_qkv"))?,
                query_norm: Norm::load(w, &format!("{p}attn.attention.q_norm"), 1e-6)?,
                key_norm: Norm::load(w, &format!("{p}attn.attention.k_norm"), 1e-6)?,
                proj: Linear::load(w, &format!("{p}attn.c_proj"))?,
                ln2: Norm::load(w, &format!("{p}ln_2"), 1e-6)?,
                fc: Linear::load(w, &format!("{p}mlp.c_fc"))?,
                out: Linear::load(w, &format!("{p}mlp.c_proj"))?,
            })
        });
        let g = "vae.geo_decoder.";
        let c = format!("{g}cross_attn_decoder.");
        let geo = Geo {
            query_proj: Linear::load(w, &format!("{g}query_proj"))?,
            ln1: Norm::load(w, &format!("{c}ln_1"), 1e-6)?,
            ln2: Norm::load(w, &format!("{c}ln_2"), 1e-6)?,
            ln3: Norm::load(w, &format!("{c}ln_3"), 1e-6)?,
            q: Linear::load(w, &format!("{c}attn.c_q"))?,
            kv: Linear::load(w, &format!("{c}attn.c_kv"))?,
            query_norm: Norm::load(w, &format!("{c}attn.attention.q_norm"), 1e-6)?,
            key_norm: Norm::load(w, &format!("{c}attn.attention.k_norm"), 1e-6)?,
            proj: Linear::load(w, &format!("{c}attn.c_proj"))?,
            fc: Linear::load(w, &format!("{c}mlp.c_fc"))?,
            out: Linear::load(w, &format!("{c}mlp.c_proj"))?,
            post: Norm::load(w, &format!("{g}ln_post"), 1e-5)?,
            head: Linear::load(w, &format!("{g}output_proj"))?,
        };
        let post_kl = Linear::load(w, "vae.post_kl")?;
        let width = post_kl.rows();
        Ok(Self { post_kl, blocks: blocks.collect::<Result<_>>()?, geo, width, heads })
    }

    fn mlp(fc: &Linear<'_>, out: &Linear<'_>, x: &[f32], rows: usize) -> Result<Vec<f32>> {
        let mut h = fc.apply(x, rows)?;
        map(&mut h, gelu_exact);
        out.apply(&h, rows)
    }

    fn decode(&self, latents: &[f32], count: usize) -> Result<Keys> {
        let (width, heads) = (self.width, self.heads);
        let dim = width / heads;
        let mut x = self.post_kl.apply(latents, count)?;
        for block in &self.blocks {
            let qkv = block.qkv.apply(&block.ln1.apply(&x, width), count)?;
            let mut parts = split_interleaved(&qkv, count, heads, dim, 3).into_iter();
            let (mut q, mut k, v) =
                (parts.next().unwrap_or_default(), parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
            block.query_norm.heads(&mut q, dim);
            block.key_norm.heads(&mut k, dim);
            let attended = attend(&q, count, &Keys::new(&k, &v, count, heads, dim), heads, dim);
            let projected = block.proj.apply(&attended, count)?;
            x.iter_mut().zip(projected).for_each(|(a, b)| *a += b);
            let m = Self::mlp(&block.fc, &block.out, &block.ln2.apply(&x, width), count)?;
            x.iter_mut().zip(m).for_each(|(a, b)| *a += b);
        }
        let kv = self.geo.kv.apply(&self.geo.ln2.apply(&x, width), count)?;
        let mut parts = split_interleaved(&kv, count, heads, dim, 2).into_iter();
        let (mut k, v) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        self.geo.key_norm.heads(&mut k, dim);
        Ok(Keys::new(&k, &v, count, heads, dim))
    }

    fn occupancy(&self, keys: &Keys, points: &[[f32; 3]]) -> Result<Vec<f32>> {
        let (width, heads) = (self.width, self.heads);
        let dim = width / heads;
        let rows = points.len();
        let fourier = self.geo.query_proj.weight.row_length();
        let freqs = (fourier / 3 - 1) / 2;
        let mut embedded = vec![0.0f32; rows * fourier];
        embedded.par_chunks_mut(fourier).zip(points.par_iter()).for_each(|(e, p)| {
            e[..3].copy_from_slice(p);
            for i in 0..3 {
                for j in 0..freqs {
                    let a = p[i] * (1u32 << j) as f32;
                    e[3 + i * freqs + j] = a.sin();
                    e[3 + 3 * freqs + i * freqs + j] = a.cos();
                }
            }
        });
        let mut x = self.geo.query_proj.apply(&embedded, rows)?;
        let mut q = self.geo.q.apply(&self.geo.ln1.apply(&x, width), rows)?;
        self.geo.query_norm.heads(&mut q, dim);
        let attended = attend(&q, rows, keys, heads, dim);
        let projected = self.geo.proj.apply(&attended, rows)?;
        x.iter_mut().zip(projected).for_each(|(a, b)| *a += b);
        let m = Self::mlp(&self.geo.fc, &self.geo.out, &self.geo.ln3.apply(&x, width), rows)?;
        x.iter_mut().zip(m).for_each(|(a, b)| *a += b);
        self.geo.head.apply(&self.geo.post.apply(&x, width), rows)
    }
}

struct Config {
    guidance_embed: bool,
    latents: usize,
    scale_factor: f32,
    dit_heads: usize,
    vae_heads: usize,
    dino_heads: usize,
}

fn config(dir: &Path) -> Result<Config> {
    let text = std::fs::read_to_string(dir.join(CONFIG))
        .context("the model's config.yaml is missing; download the model again")?;
    let value: serde_json::Value = extras::yaml::from_str(&text).context("the model's config.yaml is unreadable")?;
    let scheduler = value["scheduler"]["target"].as_str().unwrap_or_default();
    ensure!(
        scheduler.ends_with(".FlowMatchEulerDiscreteScheduler"),
        "this model uses {scheduler}, which Cascade does not run yet"
    );
    ensure!(
        value["model"]["target"].as_str().unwrap_or_default().ends_with(".Hunyuan3DDiT"),
        "only Hunyuan3D 2 shape models run in Cascade"
    );
    let encoder = &value["conditioner"]["params"]["main_image_encoder"];
    ensure!(
        encoder["type"].as_str() == Some("DinoImageEncoder")
            && encoder["kwargs"]["image_size"].as_u64() == Some(IMAGE_SIDE as u64),
        "this model reads pictures in a way Cascade does not support yet"
    );
    let number = |v: &serde_json::Value, what: &str| v.as_f64().with_context(|| format!("config.yaml has no {what}"));
    Ok(Config {
        guidance_embed: value["model"]["params"]["guidance_embed"].as_bool().unwrap_or(false),
        latents: number(&value["vae"]["params"]["num_latents"], "num_latents")? as usize,
        scale_factor: number(&value["vae"]["params"]["scale_factor"], "scale_factor")? as f32,
        dit_heads: number(&value["model"]["params"]["num_heads"], "num_heads")? as usize,
        vae_heads: number(&value["vae"]["params"]["heads"], "heads")? as usize,
        dino_heads: number(&encoder["kwargs"]["config"]["num_attention_heads"], "num_attention_heads")? as usize,
    })
}

fn foreground(image: &RgbaImage) -> Vec<bool> {
    let (w, h) = (image.width() as usize, image.height() as usize);
    let alpha: Vec<u8> = image.pixels().map(|p| p[3]).collect();
    if alpha.iter().filter(|a| **a < 250).count() > w * h / 100 {
        return alpha.iter().map(|a| *a > 0).collect();
    }
    let mut border = Vec::new();
    for x in 0..w {
        border.push(image.get_pixel(x as u32, 0).0);
        border.push(image.get_pixel(x as u32, h as u32 - 1).0);
    }
    for y in 0..h {
        border.push(image.get_pixel(0, y as u32).0);
        border.push(image.get_pixel(w as u32 - 1, y as u32).0);
    }
    let median = |c: usize| {
        let mut v: Vec<u8> = border.iter().map(|p| p[c]).collect();
        v.sort_unstable();
        v[v.len() / 2]
    };
    let background = [median(0), median(1), median(2)];
    let near = |p: [u8; 4]| (0..3).all(|c| (p[c] as i32 - background[c] as i32).abs() <= 28);
    let uniform = border.iter().filter(|p| near(**p)).count() * 10 >= border.len() * 8;
    if !uniform {
        return vec![true; w * h];
    }
    let mut outside = vec![false; w * h];
    let mut queue = VecDeque::new();
    for (i, o) in outside.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        if (x == 0 || y == 0 || x == w - 1 || y == h - 1) && near(image.get_pixel(x as u32, y as u32).0) {
            *o = true;
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        let (x, y) = (i % w, i / w);
        let mut visit = |nx: usize, ny: usize| {
            let j = ny * w + nx;
            if !outside[j] && near(image.get_pixel(nx as u32, ny as u32).0) {
                outside[j] = true;
                queue.push_back(j);
            }
        };
        if x > 0 {
            visit(x - 1, y);
        }
        if x + 1 < w {
            visit(x + 1, y);
        }
        if y > 0 {
            visit(x, y - 1);
        }
        if y + 1 < h {
            visit(x, y + 1);
        }
    }
    let kept = outside.iter().filter(|o| !**o).count();
    if kept < w * h / 200 || kept > w * h * 99 / 100 {
        return vec![true; w * h];
    }
    outside.iter().map(|o| !o).collect()
}

fn picture_square(bytes: &[u8], background: u8) -> Result<image::RgbImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let mut picture = reader.decode().context("the picture could not be decoded")?.to_rgba8();
    let mask = foreground(&picture);
    let (w, h) = (picture.width() as usize, picture.height() as usize);
    for (i, pixel) in picture.pixels_mut().enumerate() {
        if !mask[i] {
            pixel[3] = 0;
        }
    }
    let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
    for (i, m) in mask.iter().enumerate() {
        if *m && picture.as_raw()[i * 4 + 3] > 0 {
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
        }
    }
    ensure!(x0 < x1 && y0 < y1, "the picture has no visible object");
    let side = w.max(h);
    let desired = (side as f32 * 0.85) as usize;
    let scale = desired as f32 / (x1 - x0).max(y1 - y0) as f32;
    let (nw, nh) = ((((x1 - x0) as f32) * scale) as u32, (((y1 - y0) as f32) * scale) as u32);
    let crop = image::imageops::crop_imm(&picture, x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32).to_image();
    let resized = image::imageops::resize(&crop, nw.max(1), nh.max(1), FilterType::Triangle);
    let mut canvas =
        RgbaImage::from_pixel(side as u32, side as u32, image::Rgba([background, background, background, 255]));
    let (ox, oy) = ((side as u32 - nw) / 2, (side as u32 - nh) / 2);
    for (x, y, p) in resized.enumerate_pixels() {
        let a = p[3] as f32 / 255.0;
        let target = canvas.get_pixel_mut(ox + x, oy + y);
        for c in 0..3 {
            target[c] = (p[c] as f32 * a + background as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        }
    }
    Ok(DynamicImage::ImageRgba8(canvas).to_rgb8())
}

fn prepare_image(bytes: &[u8]) -> Result<Vec<f32>> {
    let square = picture_square(bytes, 255)?;
    let square = image::imageops::resize(&square, 512, 512, FilterType::CatmullRom);
    let square = image::imageops::resize(&square, IMAGE_SIDE as u32, IMAGE_SIDE as u32, FilterType::Triangle);
    let mut pixels = vec![0.0f32; 3 * IMAGE_SIDE * IMAGE_SIDE];
    for (x, y, p) in square.enumerate_pixels() {
        for c in 0..3 {
            pixels[(c * IMAGE_SIDE + y as usize) * IMAGE_SIDE + x as usize] = (p[c] as f32 / 255.0 - MEAN[c]) / STD[c];
        }
    }
    Ok(pixels)
}

struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn gaussian(&mut self) -> f32 {
        let u = self.next().max(1e-12);
        let v = self.next();
        ((-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos()) as f32
    }
}

fn resolutions(target: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut r = target;
    if r < 63 {
        out.push(r);
    }
    while r >= 63 {
        out.push(r);
        r /= 2;
    }
    out.reverse();
    out
}

fn dilate(mask: &[bool], n: usize) -> Vec<bool> {
    let pass = |src: &[bool], stride: usize| -> Vec<bool> {
        let mut out = src.to_vec();
        out.par_iter_mut().enumerate().for_each(|(i, o)| {
            if *o {
                return;
            }
            let at = (i / stride) % n;
            *o = (at > 0 && src[i - stride]) || (at + 1 < n && src[i + stride]);
        });
        out
    };
    let a = pass(mask, n * n);
    let b = pass(&a, n);
    pass(&b, 1)
}

fn near_surface(grid: &[f32], n: usize) -> Vec<bool> {
    let valid = |v: f32| v.is_finite() && v > -9000.0;
    let sign = |v: f32| {
        if v > 0.0 {
            1
        } else if v < 0.0 {
            -1
        } else {
            0
        }
    };
    (0..grid.len())
        .into_par_iter()
        .map(|idx| {
            let v = grid[idx];
            if !valid(v) {
                return false;
            }
            if v.abs() < 0.95 {
                return true;
            }
            let (i, j, k) = (idx / (n * n), (idx / n) % n, idx % n);
            let s = sign(v);
            let neighbours = [
                (i > 0).then(|| idx - n * n),
                (i + 1 < n).then(|| idx + n * n),
                (j > 0).then(|| idx - n),
                (j + 1 < n).then(|| idx + n),
                (k > 0).then(|| idx - 1),
                (k + 1 < n).then(|| idx + 1),
            ];
            neighbours.into_iter().flatten().any(|m| {
                let w = grid[m];
                sign(if valid(w) { w } else { v }) != s
            })
        })
        .collect()
}

type Field<'a> = dyn Fn(&[[f32; 3]]) -> Result<Vec<f32>> + 'a;

fn volume(field: &Field<'_>, target: usize, watch: &dyn Watch) -> Result<(Vec<f32>, usize)> {
    let levels = resolutions(target);
    let span = 2.0 * BOUND;
    let res = levels[0];
    let mut n = res + 1;
    let at = |r: usize, i: usize| -BOUND + i as f32 * span / r as f32;
    let points: Vec<[f32; 3]> =
        (0..n * n * n).map(|idx| [at(res, idx / (n * n)), at(res, (idx / n) % n), at(res, idx % n)]).collect();
    let mut grid = evaluate(field, &points, watch, 0, levels.len())?;
    for (level, &next) in levels.iter().enumerate().skip(1) {
        let mut near = near_surface(&grid, n);
        if next != *levels.last().unwrap_or(&next) {
            near = dilate(&near, n);
        }
        let m = next + 1;
        let mut wanted = vec![false; m * m * m];
        for (idx, keep) in near.iter().enumerate() {
            if *keep {
                let (i, j, k) = (idx / (n * n) * 2, (idx / n) % n * 2, idx % n * 2);
                if i < m && j < m && k < m {
                    wanted[(i * m + j) * m + k] = true;
                }
            }
        }
        let rounds = if next == *levels.last().unwrap_or(&next) { 2 } else { 1 };
        for _ in 0..rounds {
            wanted = dilate(&wanted, m);
        }
        let indices: Vec<usize> = wanted.iter().enumerate().filter_map(|(i, w)| w.then_some(i)).collect();
        let points: Vec<[f32; 3]> =
            indices.iter().map(|&idx| [at(next, idx / (m * m)), at(next, (idx / m) % m), at(next, idx % m)]).collect();
        let values = evaluate(field, &points, watch, level, levels.len())?;
        let mut fresh = vec![f32::NAN; m * m * m];
        for (idx, v) in indices.into_iter().zip(values) {
            fresh[idx] = v;
        }
        grid = fresh;
        n = m;
    }
    Ok((grid, n))
}

fn evaluate(
    field: &Field<'_>,
    points: &[[f32; 3]],
    watch: &dyn Watch,
    level: usize,
    levels: usize,
) -> Result<Vec<f32>> {
    let mut out = Vec::with_capacity(points.len());
    let chunks = points.len().div_ceil(CHUNK).max(1);
    for (c, chunk) in points.chunks(CHUNK).enumerate() {
        ensure!(!watch.cancelled(), "stopped");
        watch.stage("carving the shape", ((level * chunks + c) * 100 / (levels * chunks)) as u8);
        out.extend(field(chunk)?);
    }
    Ok(out)
}

pub(crate) fn surface(grid: &[f32], n: usize) -> Result<studio::Mesh> {
    let span = 2.0 * BOUND / (n - 1) as f32;
    let index = |i: usize, j: usize, k: usize| (i * n + j) * n + k;
    let corner_offsets: [[usize; 3]; 8] =
        [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0], [0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1]];
    let edges: [[usize; 2]; 12] =
        [[0, 1], [2, 3], [4, 5], [6, 7], [0, 2], [1, 3], [4, 6], [5, 7], [0, 4], [1, 5], [2, 6], [3, 7]];
    let cells: Vec<(usize, [f32; 3])> = (0..(n - 1) * (n - 1) * (n - 1))
        .into_par_iter()
        .filter_map(|c| {
            let (i, j, k) = (c / ((n - 1) * (n - 1)), (c / (n - 1)) % (n - 1), c % (n - 1));
            let values = corner_offsets.map(|o| grid[index(i + o[0], j + o[1], k + o[2])]);
            if values.iter().any(|v| !v.is_finite()) {
                return None;
            }
            let inside = values.iter().filter(|v| **v > 0.0).count();
            if inside == 0 || inside == 8 {
                return None;
            }
            let mut sum = [0.0f32; 3];
            let mut count = 0.0;
            for [a, b] in edges {
                let (va, vb) = (values[a], values[b]);
                if (va > 0.0) == (vb > 0.0) {
                    continue;
                }
                let t = va / (va - vb);
                for d in 0..3 {
                    let pa = corner_offsets[a][d] as f32;
                    sum[d] += pa + (corner_offsets[b][d] as f32 - pa) * t;
                }
                count += 1.0;
            }
            let base = [i, j, k];
            Some((index(i, j, k), [0, 1, 2].map(|d| -BOUND + (base[d] as f32 + sum[d] / count) * span)))
        })
        .collect();
    let mut lookup: HashMap<usize, u32> = HashMap::with_capacity(cells.len());
    let mut positions = Vec::with_capacity(cells.len());
    for (cell, p) in cells {
        lookup.insert(cell, positions.len() as u32);
        positions.push(p);
    }
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    for i in 1..n - 1 {
        for j in 1..n - 1 {
            for k in 1..n - 1 {
                let here = grid[index(i, j, k)];
                if !here.is_finite() {
                    continue;
                }
                for axis in 0..3 {
                    let (ni, nj, nk) = match axis {
                        0 => (i + 1, j, k),
                        1 => (i, j + 1, k),
                        _ => (i, j, k + 1),
                    };
                    if ni >= n || nj >= n || nk >= n {
                        continue;
                    }
                    let there = grid[index(ni, nj, nk)];
                    if !there.is_finite() || (here > 0.0) == (there > 0.0) {
                        continue;
                    }
                    let quad = match axis {
                        0 => [index(i, j - 1, k - 1), index(i, j, k - 1), index(i, j, k), index(i, j - 1, k)],
                        1 => [index(i - 1, j, k - 1), index(i, j, k - 1), index(i, j, k), index(i - 1, j, k)],
                        _ => [index(i - 1, j - 1, k), index(i, j - 1, k), index(i, j, k), index(i - 1, j, k)],
                    };
                    let Some(v) = quad.iter().map(|c| lookup.get(c).copied()).collect::<Option<Vec<u32>>>() else {
                        continue;
                    };
                    let mut direction = [0.0f32; 3];
                    direction[axis] = if here > 0.0 { 1.0 } else { -1.0 };
                    for mut t in [[v[0], v[1], v[2]], [v[0], v[2], v[3]]] {
                        let (a, b, c) = (positions[t[0] as usize], positions[t[1] as usize], positions[t[2] as usize]);
                        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                        let normal = [
                            e1[1] * e2[2] - e1[2] * e2[1],
                            e1[2] * e2[0] - e1[0] * e2[2],
                            e1[0] * e2[1] - e1[1] * e2[0],
                        ];
                        if normal[0] * direction[0] + normal[1] * direction[1] + normal[2] * direction[2] < 0.0 {
                            t.swap(1, 2);
                        }
                        triangles.push(t);
                    }
                }
            }
        }
    }
    ensure!(
        !triangles.is_empty(),
        "the model found no shape in this picture; try a clearer picture of one object on a plain background"
    );
    Ok(studio::Mesh { positions, colors: Vec::new(), triangles })
}

fn keep_main_parts(mesh: &mut studio::Mesh) {
    let count = mesh.positions.len();
    let mut parent: Vec<u32> = (0..count as u32).collect();
    fn find(parent: &mut [u32], mut x: u32) -> u32 {
        while parent[x as usize] != x {
            parent[x as usize] = parent[parent[x as usize] as usize];
            x = parent[x as usize];
        }
        x
    }
    for t in &mesh.triangles {
        let a = find(&mut parent, t[0]);
        for &v in &t[1..] {
            let b = find(&mut parent, v);
            if a != b {
                parent[b as usize] = a;
            }
        }
    }
    let roots: Vec<u32> = mesh.triangles.iter().map(|t| find(&mut parent, t[0])).collect();
    let mut sizes: HashMap<u32, usize> = HashMap::new();
    for r in &roots {
        *sizes.entry(*r).or_insert(0) += 1;
    }
    let largest = sizes.values().copied().max().unwrap_or(0);
    let triangles: Vec<[u32; 3]> =
        mesh.triangles.iter().zip(&roots).filter(|(_, r)| sizes[r] * 10 >= largest).map(|(t, _)| *t).collect();
    let mut remap = vec![u32::MAX; count];
    let mut positions = Vec::new();
    let triangles = triangles
        .into_iter()
        .map(|t| {
            t.map(|v| {
                if remap[v as usize] == u32::MAX {
                    remap[v as usize] = positions.len() as u32;
                    positions.push(mesh.positions[v as usize]);
                }
                remap[v as usize]
            })
        })
        .collect();
    mesh.positions = positions;
    mesh.triangles = triangles;
}

fn stand(mesh: &mut studio::Mesh) {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for p in &mesh.positions {
        for d in 0..3 {
            min[d] = min[d].min(p[d]);
            max[d] = max[d].max(p[d]);
        }
    }
    let extent = (0..3).map(|d| max[d] - min[d]).fold(0.0f32, f32::max).max(1e-6);
    let scale = 1.0 / extent;
    let center = [(min[0] + max[0]) / 2.0, min[1], (min[2] + max[2]) / 2.0];
    for p in &mut mesh.positions {
        for d in 0..3 {
            p[d] = (p[d] - center[d]) * scale;
        }
    }
}

const TRIPO_WEIGHTS: &str = "model.safetensors";
const TRIPO_CHECKPOINT: &str = "model.ckpt";
const TRIPO_PATCH: usize = 16;
const TRIPO_THRESHOLD: f32 = 25.0;

struct TripoConfig {
    side: usize,
    plane: usize,
    heads: usize,
    density_bias: f32,
}

fn tripo_config(dir: &Path) -> Result<TripoConfig> {
    let text = std::fs::read_to_string(dir.join(CONFIG))
        .context("the model's config.yaml is missing; download the model again")?;
    let value: serde_json::Value = extras::yaml::from_str(&text).context("the model's config.yaml is unreadable")?;
    ensure!(
        value["backbone_cls"].as_str().unwrap_or_default().ends_with("Transformer1D")
            && value["decoder_cls"].as_str().unwrap_or_default().ends_with("NeRFMLP"),
        "this is not a TripoSR model"
    );
    ensure!(
        value["renderer"]["density_activation"].as_str() == Some("exp")
            && value["renderer"]["feature_reduction"].as_str().unwrap_or("concat") == "concat",
        "this TripoSR model decodes shapes in a way Cascade does not run yet"
    );
    let number = |v: &serde_json::Value, what: &str| v.as_f64().with_context(|| format!("config.yaml has no {what}"));
    Ok(TripoConfig {
        side: number(&value["cond_image_size"], "cond_image_size")? as usize,
        plane: number(&value["tokenizer"]["plane_size"], "plane_size")? as usize,
        heads: number(&value["backbone"]["num_attention_heads"], "num_attention_heads")? as usize,
        density_bias: value["renderer"]["density_bias"].as_f64().unwrap_or(-1.0) as f32,
    })
}

fn is_tripo(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join(CONFIG)).is_ok_and(|t| t.contains("image_tokenizer_cls"))
}

fn tripo_weights(dir: &Path) -> Result<PathBuf> {
    use std::io::Write;
    let target = dir.join(TRIPO_WEIGHTS);
    if target.is_file() {
        return Ok(target);
    }
    let source = dir.join(TRIPO_CHECKPOINT);
    ensure!(source.is_file(), "TripoSR's weights are missing; download the model again");
    let checkpoint = crate::torchfile::Checkpoint::open(&source, 4 << 30)?;
    let mut names: Vec<&String> = checkpoint
        .tensors
        .iter()
        .filter(|(_, t)| {
            matches!(t.kind, crate::torchfile::Kind::F32 | crate::torchfile::Kind::F16 | crate::torchfile::Kind::Bf16)
        })
        .map(|(n, _)| n)
        .collect();
    names.sort();
    let mut header = serde_json::Map::new();
    let mut offset = 0usize;
    for name in &names {
        let shape = &checkpoint.tensors[*name].shape;
        let bytes = shape.iter().product::<usize>() * 4;
        header.insert(
            (*name).clone(),
            serde_json::json!({"dtype": "F32", "shape": shape, "data_offsets": [offset, offset + bytes]}),
        );
        offset += bytes;
    }
    let mut text = serde_json::to_vec(&header)?;
    while !text.len().is_multiple_of(8) {
        text.push(b' ');
    }
    let partial = dir.join(format!("{TRIPO_WEIGHTS}.partial"));
    let mut out = std::io::BufWriter::new(std::fs::File::create(&partial)?);
    out.write_all(&(text.len() as u64).to_le_bytes())?;
    out.write_all(&text)?;
    for name in &names {
        let (_, values) = checkpoint.f32(name)?;
        for v in values {
            out.write_all(&v.to_le_bytes())?;
        }
    }
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    drop(checkpoint);
    std::fs::rename(&partial, &target)?;
    let _ = std::fs::remove_file(&source);
    Ok(target)
}

fn cubic_weights(t: f32) -> [f32; 4] {
    let a = -0.75f32;
    let near = |x: f32| ((a + 2.0) * x - (a + 3.0)) * x * x + 1.0;
    let far = |x: f32| ((a * x - 5.0 * a) * x + 8.0 * a) * x - 4.0 * a;
    [far(t + 1.0), near(t), near(1.0 - t), far(2.0 - t)]
}

fn resize_positions(position: &[f32], width: usize, from: usize, to: usize) -> Vec<f32> {
    if from == to {
        return position.to_vec();
    }
    let grid = &position[width..];
    let scale = from as f32 / to as f32;
    let taps = |o: usize| -> ([usize; 4], [f32; 4]) {
        let source = scale * (o as f32 + 0.5) - 0.5;
        let floor = source.floor();
        let weights = cubic_weights(source - floor);
        let index = [0, 1, 2, 3].map(|k| (floor as i64 - 1 + k).clamp(0, from as i64 - 1) as usize);
        (index, weights)
    };
    let mut out = position[..width].to_vec();
    out.resize(width * (1 + to * to), 0.0);
    for y in 0..to {
        let (ys, wy) = taps(y);
        for x in 0..to {
            let (xs, wx) = taps(x);
            let target = &mut out[width * (1 + y * to + x)..width * (2 + y * to + x)];
            for i in 0..4 {
                for j in 0..4 {
                    let w = wy[i] * wx[j];
                    let src = &grid[(ys[i] * from + xs[j]) * width..(ys[i] * from + xs[j] + 1) * width];
                    target.iter_mut().zip(src).for_each(|(t, s)| *t += w * s);
                }
            }
        }
    }
    out
}

struct VitLayer<'a> {
    before: Norm,
    query: Linear<'a>,
    key: Linear<'a>,
    value: Linear<'a>,
    output: Linear<'a>,
    after: Norm,
    inner: Linear<'a>,
    outer: Linear<'a>,
}

struct Vit<'a> {
    patch: Linear<'a>,
    cls: Vec<f32>,
    position: Vec<f32>,
    layers: Vec<VitLayer<'a>>,
    norm: Norm,
    width: usize,
    heads: usize,
}

impl<'a> Vit<'a> {
    fn load(w: &'a Weights) -> Result<Self> {
        let p = "image_tokenizer.model.";
        let count = w.count(&format!("{p}encoder.layer."));
        ensure!(count > 0, "the weights have no image encoder");
        let eps = 1e-12;
        let layers = (0..count)
            .map(|i| {
                let l = format!("{p}encoder.layer.{i}.");
                Ok(VitLayer {
                    before: Norm::load(w, &format!("{l}layernorm_before"), eps)?,
                    query: Linear::load(w, &format!("{l}attention.attention.query"))?,
                    key: Linear::load(w, &format!("{l}attention.attention.key"))?,
                    value: Linear::load(w, &format!("{l}attention.attention.value"))?,
                    output: Linear::load(w, &format!("{l}attention.output.dense"))?,
                    after: Norm::load(w, &format!("{l}layernorm_after"), eps)?,
                    inner: Linear::load(w, &format!("{l}intermediate.dense"))?,
                    outer: Linear::load(w, &format!("{l}output.dense"))?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let cls = w.vector(&format!("{p}embeddings.cls_token"))?;
        let width = cls.len();
        ensure!(width % 64 == 0, "the image encoder has an unexpected width");
        Ok(Self {
            patch: Linear::load(w, &format!("{p}embeddings.patch_embeddings.projection"))?,
            cls,
            position: w.vector(&format!("{p}embeddings.position_embeddings"))?,
            layers,
            norm: Norm::load(w, &format!("{p}layernorm"), eps)?,
            width,
            heads: width / 64,
        })
    }

    fn encode(&self, pixels: &[f32], side: usize, watch: &dyn Watch) -> Result<Vec<f32>> {
        let grid = side / TRIPO_PATCH;
        let tokens = grid * grid + 1;
        let width = self.width;
        let trained = ((self.position.len() / width - 1) as f64).sqrt() as usize;
        ensure!(
            trained * trained + 1 == self.position.len() / width,
            "the image encoder has unusual position embeddings"
        );
        let position = resize_positions(&self.position, width, trained, grid);
        let area = TRIPO_PATCH * TRIPO_PATCH;
        let mut patches = vec![0.0f32; grid * grid * 3 * area];
        patches.par_chunks_mut(3 * area).enumerate().for_each(|(at, patch)| {
            let (py, px) = (at / grid, at % grid);
            for c in 0..3 {
                for ky in 0..TRIPO_PATCH {
                    for kx in 0..TRIPO_PATCH {
                        patch[(c * TRIPO_PATCH + ky) * TRIPO_PATCH + kx] =
                            pixels[(c * side + py * TRIPO_PATCH + ky) * side + px * TRIPO_PATCH + kx];
                    }
                }
            }
        });
        let embedded = self.patch.apply(&patches, grid * grid)?;
        let mut x = Vec::with_capacity(tokens * width);
        x.extend_from_slice(&self.cls);
        x.extend_from_slice(&embedded);
        x.iter_mut().zip(&position).for_each(|(v, p)| *v += p);
        let dim = width / self.heads;
        for (i, layer) in self.layers.iter().enumerate() {
            ensure!(!watch.cancelled(), "stopped");
            watch.stage("reading the picture", (i * 100 / self.layers.len()) as u8);
            let h = layer.before.apply(&x, width);
            let (q, k, v) =
                (layer.query.apply(&h, tokens)?, layer.key.apply(&h, tokens)?, layer.value.apply(&h, tokens)?);
            let attended = attend(&q, tokens, &Keys::new(&k, &v, tokens, self.heads, dim), self.heads, dim);
            add_into(&mut x, &layer.output.apply(&attended, tokens)?);
            let mut inner = layer.inner.apply(&layer.after.apply(&x, width), tokens)?;
            map(&mut inner, gelu_exact);
            add_into(&mut x, &layer.outer.apply(&inner, tokens)?);
        }
        Ok(self.norm.apply(&x, width))
    }
}

struct TripoBlock<'a> {
    norm1: Norm,
    self_q: Linear<'a>,
    self_k: Linear<'a>,
    self_v: Linear<'a>,
    self_out: Linear<'a>,
    norm2: Norm,
    cross_q: Linear<'a>,
    cross_k: Linear<'a>,
    cross_v: Linear<'a>,
    cross_out: Linear<'a>,
    norm3: Norm,
    ff_in: Linear<'a>,
    ff_out: Linear<'a>,
}

struct Backbone<'a> {
    group_weight: Vec<f32>,
    group_bias: Vec<f32>,
    proj_in: Linear<'a>,
    blocks: Vec<TripoBlock<'a>>,
    proj_out: Linear<'a>,
    heads: usize,
}

impl<'a> Backbone<'a> {
    fn load(w: &'a Weights, heads: usize) -> Result<Self> {
        let p = "backbone.";
        let count = w.count(&format!("{p}transformer_blocks."));
        ensure!(count > 0, "the weights have no shape transformer");
        let blocks = (0..count)
            .map(|i| {
                let b = format!("{p}transformer_blocks.{i}.");
                Ok(TripoBlock {
                    norm1: Norm::load(w, &format!("{b}norm1"), 1e-5)?,
                    self_q: Linear::load(w, &format!("{b}attn1.to_q"))?,
                    self_k: Linear::load(w, &format!("{b}attn1.to_k"))?,
                    self_v: Linear::load(w, &format!("{b}attn1.to_v"))?,
                    self_out: Linear::load(w, &format!("{b}attn1.to_out.0"))?,
                    norm2: Norm::load(w, &format!("{b}norm2"), 1e-5)?,
                    cross_q: Linear::load(w, &format!("{b}attn2.to_q"))?,
                    cross_k: Linear::load(w, &format!("{b}attn2.to_k"))?,
                    cross_v: Linear::load(w, &format!("{b}attn2.to_v"))?,
                    cross_out: Linear::load(w, &format!("{b}attn2.to_out.0"))?,
                    norm3: Norm::load(w, &format!("{b}norm3"), 1e-5)?,
                    ff_in: Linear::load(w, &format!("{b}ff.net.0.proj"))?,
                    ff_out: Linear::load(w, &format!("{b}ff.net.2"))?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            group_weight: w.vector(&format!("{p}norm.weight"))?,
            group_bias: w.vector(&format!("{p}norm.bias"))?,
            proj_in: Linear::load(w, &format!("{p}proj_in"))?,
            blocks,
            proj_out: Linear::load(w, &format!("{p}proj_out"))?,
            heads,
        })
    }

    fn forward(
        &self,
        tokens: &[f32],
        length: usize,
        image: &[f32],
        image_rows: usize,
        watch: &dyn Watch,
    ) -> Result<Vec<f32>> {
        let channels = self.group_weight.len();
        let groups = 32;
        let per = channels / groups;
        let mut normed = tokens.to_vec();
        normed.par_chunks_mut(per * length).enumerate().for_each(|(g, chunk)| {
            let n = chunk.len() as f64;
            let mean = chunk.iter().map(|v| *v as f64).sum::<f64>() / n;
            let var = chunk.iter().map(|v| (*v as f64 - mean).powi(2)).sum::<f64>() / n;
            let inv = 1.0 / (var + 1e-6).sqrt();
            for (c, row) in chunk.chunks_mut(length).enumerate() {
                let (scale, shift) = (self.group_weight[g * per + c], self.group_bias[g * per + c]);
                row.iter_mut().for_each(|v| *v = ((*v as f64 - mean) * inv) as f32 * scale + shift);
            }
        });
        let mut rows = vec![0.0f32; length * channels];
        rows.par_chunks_mut(channels).enumerate().for_each(|(l, row)| {
            for (c, v) in row.iter_mut().enumerate() {
                *v = normed[c * length + l];
            }
        });
        drop(normed);
        let mut x = self.proj_in.apply(&rows, length)?;
        let width = x.len() / length;
        let dim = width / self.heads;
        for (i, block) in self.blocks.iter().enumerate() {
            ensure!(!watch.cancelled(), "stopped");
            watch.stage("shaping", (i * 100 / self.blocks.len()) as u8);
            let h = block.norm1.apply(&x, width);
            let (q, k, v) =
                (block.self_q.apply(&h, length)?, block.self_k.apply(&h, length)?, block.self_v.apply(&h, length)?);
            let attended = attend(&q, length, &Keys::new(&k, &v, length, self.heads, dim), self.heads, dim);
            add_into(&mut x, &block.self_out.apply(&attended, length)?);
            let h = block.norm2.apply(&x, width);
            let q = block.cross_q.apply(&h, length)?;
            let (k, v) = (block.cross_k.apply(image, image_rows)?, block.cross_v.apply(image, image_rows)?);
            let attended = attend(&q, length, &Keys::new(&k, &v, image_rows, self.heads, dim), self.heads, dim);
            add_into(&mut x, &block.cross_out.apply(&attended, length)?);
            let inner = block.ff_in.apply(&block.norm3.apply(&x, width), length)?;
            let half = inner.len() / length / 2;
            let mut gated = vec![0.0f32; length * half];
            gated.par_chunks_mut(half).zip(inner.par_chunks(half * 2)).for_each(|(g, u)| {
                for j in 0..half {
                    g[j] = u[j] * gelu_exact(u[half + j]);
                }
            });
            add_into(&mut x, &block.ff_out.apply(&gated, length)?);
        }
        let out = self.proj_out.apply(&x, length)?;
        let mut result = tokens.to_vec();
        result.par_chunks_mut(length).enumerate().for_each(|(c, row)| {
            for (l, v) in row.iter_mut().enumerate() {
                *v += out[l * channels + c];
            }
        });
        Ok(result)
    }
}

struct Triplane {
    planes: Vec<f32>,
    channels: usize,
    side: usize,
}

fn upsample(w: &Weights, tokens: &[f32], channels: usize, plane: usize) -> Result<Triplane> {
    let weight = w.vector("post_processor.upsample.weight")?;
    let bias = w.vector("post_processor.upsample.bias")?;
    let out_channels = bias.len();
    ensure!(weight.len() == channels * out_channels * 4, "the triplane upsampler does not fit the shape transformer");
    let outputs = out_channels * 4;
    let mut transposed = vec![0.0f32; outputs * channels];
    for ci in 0..channels {
        for o in 0..outputs {
            transposed[o * channels + ci] = weight[ci * outputs + o];
        }
    }
    let length = tokens.len() / channels;
    let mut rows = vec![0.0f32; length * channels];
    rows.par_chunks_mut(channels).enumerate().for_each(|(l, row)| {
        for (c, v) in row.iter_mut().enumerate() {
            *v = tokens[c * length + l];
        }
    });
    let mixed = gemm::dense(&rows, length, &transposed, outputs, channels);
    let side = plane * 2;
    let mut planes = vec![0.0f32; 3 * out_channels * side * side];
    for (l, values) in mixed.chunks(outputs).enumerate() {
        let (p, y, x) = (l / (plane * plane), (l / plane) % plane, l % plane);
        for co in 0..out_channels {
            for dy in 0..2 {
                for dx in 0..2 {
                    planes[((p * out_channels + co) * side + 2 * y + dy) * side + 2 * x + dx] =
                        values[co * 4 + dy * 2 + dx] + bias[co];
                }
            }
        }
    }
    Ok(Triplane { planes, channels: out_channels, side })
}

struct Nerf {
    layers: Vec<(Vec<f32>, Vec<f32>)>,
}

impl Nerf {
    fn load(w: &Weights) -> Result<Self> {
        let mut indices: Vec<usize> = w
            .entries
            .keys()
            .filter_map(|k| k.strip_prefix("decoder.layers.")?.strip_suffix(".weight")?.parse().ok())
            .collect();
        indices.sort_unstable();
        ensure!(indices.len() >= 2, "the weights have no shape decoder");
        let layers = indices
            .iter()
            .map(|i| {
                Ok((w.vector(&format!("decoder.layers.{i}.weight"))?, w.vector(&format!("decoder.layers.{i}.bias"))?))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self { layers })
    }

    fn features(&self, triplane: &Triplane, points: &[[f32; 3]]) -> Vec<f32> {
        let (c, s) = (triplane.channels, triplane.side);
        let mut out = vec![0.0f32; points.len() * 3 * c];
        out.par_chunks_mut(3 * c).zip(points.par_iter()).for_each(|(row, p)| {
            for (plane, (u, v)) in [(p[0], p[1]), (p[0], p[2]), (p[1], p[2])].into_iter().enumerate() {
                let fx = ((u + 1.0) * s as f32 - 1.0) / 2.0;
                let fy = ((v + 1.0) * s as f32 - 1.0) / 2.0;
                let (x0, y0) = (fx.floor(), fy.floor());
                let (tx, ty) = (fx - x0, fy - y0);
                let target = &mut row[plane * c..(plane + 1) * c];
                for (dy, wy) in [(0i64, 1.0 - ty), (1, ty)] {
                    for (dx, wx) in [(0i64, 1.0 - tx), (1, tx)] {
                        let (xi, yi) = (x0 as i64 + dx, y0 as i64 + dy);
                        if xi < 0 || yi < 0 || xi >= s as i64 || yi >= s as i64 {
                            continue;
                        }
                        let weight = wx * wy;
                        let base = plane * c * s * s + yi as usize * s + xi as usize;
                        for (ch, t) in target.iter_mut().enumerate() {
                            *t += weight * triplane.planes[base + ch * s * s];
                        }
                    }
                }
            }
        });
        out
    }

    fn query(&self, triplane: &Triplane, points: &[[f32; 3]]) -> Vec<f32> {
        let mut x = self.features(triplane, points);
        let rows = points.len();
        let last = self.layers.len() - 1;
        for (i, (weight, bias)) in self.layers.iter().enumerate() {
            let cols = x.len() / rows;
            let mut y = gemm::dense(&x, rows, weight, bias.len(), cols);
            y.par_chunks_mut(bias.len()).for_each(|row| {
                row.iter_mut().zip(bias).for_each(|(v, b)| *v += b);
                if i < last {
                    row.iter_mut().for_each(|v| *v = silu(*v));
                }
            });
            x = y;
        }
        x
    }
}

fn prepare_tripo_image(bytes: &[u8], side: usize) -> Result<Vec<f32>> {
    let square = picture_square(bytes, 128)?;
    let square = image::imageops::resize(&square, side as u32, side as u32, FilterType::Triangle);
    let mut pixels = vec![0.0f32; 3 * side * side];
    for (x, y, p) in square.enumerate_pixels() {
        for c in 0..3 {
            pixels[(c * side + y as usize) * side + x as usize] = (p[c] as f32 / 255.0 - MEAN[c]) / STD[c];
        }
    }
    Ok(pixels)
}

fn tripo_generate(dir: &Path, picture: &[u8], options: &Options, watch: &dyn Watch) -> Result<(Vec<u8>, Report)> {
    let started = std::time::Instant::now();
    ensure!((64..=384).contains(&options.resolution), "resolution must be between 64 and 384");
    ensure!((1_000..=1_000_000).contains(&options.faces), "faces must be between 1,000 and 1,000,000");
    let config = tripo_config(dir)?;
    watch.stage("loading the model", 0);
    let weights = Weights::open(&tripo_weights(dir)?)?;
    let pixels = prepare_tripo_image(picture, config.side)?;
    let _gpu = crate::train::device::begin();
    let (field, triplane_of) = tripo_field(&weights, &config, &pixels, watch)?;
    let nerf = &field;
    let bias = config.density_bias;
    let density = |points: &[[f32; 3]]| -> Result<Vec<f32>> {
        let scaled: Vec<[f32; 3]> = points.iter().map(|p| p.map(|v| v / BOUND)).collect();
        Ok(nerf
            .query(&triplane_of, &scaled)
            .chunks(4)
            .map(|o| (o[0] + bias).exp().min(1e4) - TRIPO_THRESHOLD)
            .collect())
    };
    watch.stage("carving the shape", 0);
    let (grid, n) = volume(&density, options.resolution, watch)?;
    watch.stage("building the surface", 0);
    let mut mesh = surface(&grid, n)?;
    drop(grid);
    keep_main_parts(&mut mesh);
    mesh.colors = vec![[0.8; 3]; mesh.positions.len()];
    watch.stage("simplifying", 50);
    studio::decimate(&mut mesh, options.faces);
    let scaled: Vec<[f32; 3]> = mesh.positions.iter().map(|p| p.map(|v| v / BOUND)).collect();
    mesh.colors = nerf
        .query(&triplane_of, &scaled)
        .chunks(4)
        .map(|o| [o[1], o[2], o[3]].map(|v| studio::to_linear(1.0 / (1.0 + (-v).exp()))))
        .collect();
    for p in &mut mesh.positions {
        *p = [-p[1], p[2], p[0]];
    }
    stand(&mut mesh);
    let normals = studio::vertex_normals(&mesh.positions, &mesh.triangles);
    let glb = studio::write(&mesh.positions, &normals, None, Some(&mesh.colors), &mesh.triangles, None, 0.0, 0.8)?;
    let device = crate::train::device::status().unwrap_or_else(|| "CPU".into());
    Ok((
        glb,
        Report {
            model: "TripoSR".into(),
            steps: 0,
            seed: 0,
            resolution: options.resolution,
            triangles: mesh.triangles.len(),
            vertices: mesh.positions.len(),
            seconds: started.elapsed().as_secs_f32(),
            device,
        },
    ))
}

fn tripo_field(weights: &Weights, config: &TripoConfig, pixels: &[f32], watch: &dyn Watch) -> Result<(Nerf, Triplane)> {
    let vit = Vit::load(weights)?;
    let image = vit.encode(pixels, config.side, watch)?;
    let image_rows = image.len() / vit.width;
    drop(vit);
    let embeddings = weights.vector("tokenizer.embeddings")?;
    let length = 3 * config.plane * config.plane;
    let channels = embeddings.len() / length;
    let mut tokens = vec![0.0f32; channels * length];
    for p in 0..3 {
        for c in 0..channels {
            let from = &embeddings[(p * channels + c) * config.plane * config.plane
                ..(p * channels + c + 1) * config.plane * config.plane];
            tokens[c * length + p * config.plane * config.plane..c * length + (p + 1) * config.plane * config.plane]
                .copy_from_slice(from);
        }
    }
    let backbone = Backbone::load(weights, config.heads)?;
    let tokens = backbone.forward(&tokens, length, &image, image_rows, watch)?;
    drop(backbone);
    let triplane = upsample(weights, &tokens, channels, config.plane)?;
    Ok((Nerf::load(weights)?, triplane))
}

pub fn generate(dir: &Path, picture: &[u8], options: &Options, watch: &dyn Watch) -> Result<(Vec<u8>, Report)> {
    if is_tripo(dir) {
        return tripo_generate(dir, picture, options, watch);
    }
    let started = std::time::Instant::now();
    ensure!((1..=100).contains(&options.steps), "steps must be between 1 and 100");
    ensure!(
        options.guidance.is_finite() && (0.0..=20.0).contains(&options.guidance),
        "guidance must be between 0 and 20"
    );
    ensure!((64..=384).contains(&options.resolution), "resolution must be between 64 and 384");
    ensure!((1_000..=1_000_000).contains(&options.faces), "faces must be between 1,000 and 1,000,000");
    let config = config(dir)?;
    watch.stage("loading the model", 0);
    let weights = Weights::open(&dir.join(WEIGHTS))?;
    let pixels = prepare_image(picture)?;
    let _gpu = crate::train::device::begin();
    let dino = Dino::load(&weights, config.dino_heads)?;
    let dit = Dit::load(&weights, config.dit_heads)?;
    let vae = Vae::load(&weights, config.vae_heads)?;
    ensure!(dit.cond_in.weight.row_length() == dino.width, "the image encoder and the shape model do not fit together");
    let features = dino.encode(&pixels, watch)?;
    drop(dino);
    let context = features.len() / dit.cond_in.weight.row_length();
    let guided = !config.guidance_embed && options.guidance > 0.0;
    let cond = dit.cond_in.apply(&features, context)?;
    let cond = if guided {
        let empty = dit.cond_in.apply(&vec![0.0f32; features.len()], context)?;
        [cond, empty].concat()
    } else {
        cond
    };
    let batch = if guided { 2 } else { 1 };
    let channels = dit.final_linear.rows();
    let seed = options.seed.unwrap_or_else(|| crate::vault::random_bytes::<8>().map(u64::from_le_bytes).unwrap_or(7));
    let mut noise = Noise(seed);
    let mut latents: Vec<f32> = (0..config.latents * channels).map(|_| noise.gaussian()).collect();
    let steps = options.steps;
    let sigmas: Vec<f32> = (0..steps)
        .map(|i| if steps == 1 { 0.0 } else { i as f32 / (steps - 1) as f32 })
        .chain(std::iter::once(1.0))
        .collect();
    for i in 0..steps {
        let delta = sigmas[i + 1] - sigmas[i];
        if delta == 0.0 {
            continue;
        }
        ensure!(!watch.cancelled(), "stopped");
        watch.stage("shaping", (i * 100 / steps) as u8);
        let vec = dit.vector(sigmas[i], config.guidance_embed.then_some(options.guidance))?;
        let input = if guided { [latents.clone(), latents.clone()].concat() } else { latents.clone() };
        let velocity = dit.forward(&input, config.latents, &cond, context, batch, &vec)?;
        let size = latents.len();
        for (j, x) in latents.iter_mut().enumerate() {
            let v = if guided {
                velocity[size + j] + options.guidance * (velocity[j] - velocity[size + j])
            } else {
                velocity[j]
            };
            *x += delta * v;
        }
    }
    drop(dit);
    latents.iter_mut().for_each(|v| *v /= config.scale_factor);
    watch.stage("carving the shape", 0);
    let keys = vae.decode(&latents, config.latents)?;
    let (grid, n) = volume(&|points| vae.occupancy(&keys, points), options.resolution, watch)?;
    watch.stage("building the surface", 0);
    let mut mesh = surface(&grid, n)?;
    drop(grid);
    keep_main_parts(&mut mesh);
    mesh.colors = vec![[0.8; 3]; mesh.positions.len()];
    watch.stage("simplifying", 50);
    studio::decimate(&mut mesh, options.faces);
    stand(&mut mesh);
    let normals = studio::vertex_normals(&mesh.positions, &mesh.triangles);
    let glb = studio::write(&mesh.positions, &normals, None, None, &mesh.triangles, None, 0.0, 0.7)?;
    let device = crate::train::device::status().unwrap_or_else(|| "CPU".into());
    Ok((
        glb,
        Report {
            model: dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            steps,
            seed,
            resolution: options.resolution,
            triangles: mesh.triangles.len(),
            vertices: mesh.positions.len(),
            seconds: started.elapsed().as_secs_f32(),
            device,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_resolutions_like_the_reference() {
        assert_eq!(resolutions(256), vec![64, 128, 256]);
        assert_eq!(resolutions(384), vec![96, 192, 384]);
        assert_eq!(resolutions(40), vec![40]);
    }

    #[test]
    fn a_sphere_field_becomes_a_closed_surface() {
        let n = 33;
        let grid: Vec<f32> = (0..n * n * n)
            .map(|idx| {
                let p =
                    [idx / (n * n), (idx / n) % n, idx % n].map(|v| -BOUND + v as f32 * 2.0 * BOUND / (n - 1) as f32);
                0.6 - (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()
            })
            .collect();
        let mesh = surface(&grid, n).unwrap();
        assert!(mesh.triangles.len() > 500);
    }
}
