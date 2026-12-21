//! Picture, video and 3D generation with flow matching: a bidirectional transformer over patches learns the velocity
//! that carries noise to data along straight paths (rectified flow), conditioned on the prompt and the time. Sampling
//! integrates that velocity from noise in a few Euler steps, with classifier-free guidance from the samples trained
//! without their prompt.
//!
//! - Pictures: square RGB, `patch x patch` squares as tokens.
//! - Videos: `frames` such pictures, all patches of all frames attending to each other (spatio-temporal attention),
//!   with separate learned positions for place and time.
//! - Shapes: an occupancy grid of `voxels`³ cells, `patch`³ cubes as tokens, turned into a mesh after sampling.
//!
//! Data: a folder of pictures, videos or 3D models (.glb, .obj, .stl), or a JSONL file with lines such as
//! `{"image": "red-car.png", "text": "a red car"}` (`video` and `model` keys for the other kinds).

use super::media;
use super::{
    Answer, Builder, Job, Kind, Request, Saved, Spec, Stack, dense, fit, jsonl, p, resolve, save, text_of, timestep,
    tokenizer,
};
use crate::train::grad::{Graph, Param, Unary, V};
use crate::train::{Progress, Rng};
use anyhow::{Context, Result, bail, ensure};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const TIME_DIMS: usize = 64;
const MAX_FILES: usize = 100_000;

/// Token count and values per token of a kind.
fn layout(spec: &Spec) -> (usize, usize) {
    let (s, p) = (spec.image_size, spec.patch);
    match spec.kind {
        Kind::Image => ((s / p).pow(2), 3 * p * p),
        Kind::Video => (spec.frames * (s / p).pow(2), 3 * p * p),
        _ => ((spec.voxels / p).pow(3), p * p * p),
    }
}

/// Raw values (pixels or cells) to tokens: one row per patch.
fn patchify(spec: &Spec, raw: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(raw.len());
    let p = spec.patch;
    match spec.kind {
        Kind::Image | Kind::Video => {
            let s = spec.image_size;
            let per = s / p;
            for frame in raw.chunks(s * s * 3) {
                for py in 0..per {
                    for px in 0..per {
                        for y in 0..p {
                            let at = ((py * p + y) * s + px * p) * 3;
                            out.extend_from_slice(&frame[at..at + p * 3]);
                        }
                    }
                }
            }
        }
        _ => {
            let n = spec.voxels;
            let per = n / p;
            for (bi, bj, bk) in (0..per).flat_map(|i| (0..per).flat_map(move |j| (0..per).map(move |k| (i, j, k)))) {
                for i in 0..p {
                    for j in 0..p {
                        let at = ((bi * p + i) * n + bj * p + j) * n + bk * p;
                        out.extend_from_slice(&raw[at..at + p]);
                    }
                }
            }
        }
    }
    out
}

/// The inverse of [`patchify`].
fn unpatchify(spec: &Spec, tokens: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0f32; tokens.len()];
    let p = spec.patch;
    let mut it = tokens.iter().copied();
    match spec.kind {
        Kind::Image | Kind::Video => {
            let s = spec.image_size;
            let per = s / p;
            for frame in out.chunks_mut(s * s * 3) {
                for py in 0..per {
                    for px in 0..per {
                        for y in 0..p {
                            let at = ((py * p + y) * s + px * p) * 3;
                            for v in &mut frame[at..at + p * 3] {
                                *v = it.next().unwrap_or(0.0);
                            }
                        }
                    }
                }
            }
        }
        _ => {
            let n = spec.voxels;
            let per = n / p;
            for (bi, bj, bk) in (0..per).flat_map(|i| (0..per).flat_map(move |j| (0..per).map(move |k| (i, j, k)))) {
                for i in 0..p {
                    for j in 0..p {
                        let at = ((bi * p + i) * n + bj * p + j) * n + bk * p;
                        for v in &mut out[at..at + p] {
                            *v = it.next().unwrap_or(0.0);
                        }
                    }
                }
            }
        }
    }
    out
}

struct Model {
    input: usize,
    input_bias: usize,
    positions: usize,
    /// Video only: a learned vector per frame, added to every patch of that frame.
    times: Option<usize>,
    time_in: usize,
    time_out: usize,
    words: usize,
    words_out: usize,
    stack: Stack,
    output: usize,
    output_bias: usize,
}

fn build(spec: &Spec, vocab: usize, rng: &mut Rng) -> (Model, Vec<Param>) {
    let mut b = Builder::new(rng);
    let (tokens, values) = layout(spec);
    let w = spec.width;
    let per_frame = if spec.kind == Kind::Video { tokens / spec.frames } else { tokens };
    let model = Model {
        input: b.matrix("x_embd.weight", w, values, 0.02),
        input_bias: b.zeros("x_embd.bias", 1, w),
        positions: b.matrix("position_embd.weight", per_frame, w, 0.02),
        times: (spec.kind == Kind::Video).then(|| b.matrix("frame_embd.weight", spec.frames, w, 0.02)),
        time_in: b.matrix("t_embd.0.weight", w, TIME_DIMS, 0.02),
        time_out: b.matrix("t_embd.2.weight", w, w, 0.02),
        words: b.matrix("token_embd.weight", vocab, w, 0.02),
        words_out: b.matrix("prompt_proj.weight", w, w, 0.02),
        stack: Stack::new(&mut b, "blk", w, spec.layers, spec.heads, spec.feed_forward, false),
        // The output starts at zero so the first prediction is "no motion", which keeps early training stable.
        output: b.zeros("x_out.weight", values, w),
        output_bias: b.zeros("x_out.bias", 1, values),
    };
    (model, b.params)
}

impl Model {
    /// The velocity at time `t` of the noisy tokens `x`, given the prompt's tokens (empty for none).
    fn velocity(
        &self,
        graph: &mut Graph<'_>,
        params: &[Param],
        spec: &Spec,
        x: &[f32],
        t: f32,
        prompt: &[u32],
    ) -> Result<V> {
        let (tokens, values) = layout(spec);
        let xv = graph.constant(tokens, values, x.to_vec());
        let mut h = dense(graph, params, xv, self.input, Some(self.input_bias));
        let per_frame = params[self.positions].rows;
        let place: Vec<u32> = (0..tokens).map(|i| (i % per_frame) as u32).collect();
        let table = p(graph, params, self.positions);
        let pos = graph.gather(table, &place);
        h = graph.add(h, pos);
        if let Some(times) = self.times {
            let frame: Vec<u32> = (0..tokens).map(|i| (i / per_frame) as u32).collect();
            let table = p(graph, params, times);
            let when = graph.gather(table, &frame);
            h = graph.add(h, when);
        }
        // Conditioning: the time and the prompt become one vector added to every token.
        let tv = graph.constant(1, TIME_DIMS, timestep(t, TIME_DIMS));
        let c = dense(graph, params, tv, self.time_in, None);
        let c = graph.unary(c, Unary::Silu);
        let mut c = dense(graph, params, c, self.time_out, None);
        if !prompt.is_empty() {
            let table = p(graph, params, self.words);
            let words = graph.gather(table, prompt);
            let words = graph.mean_rows(words);
            let words = dense(graph, params, words, self.words_out, None);
            c = graph.add(c, words);
        }
        h = graph.add_row(h, c);
        let h = self.stack.forward(graph, params, h);
        let h = graph.add_row(h, c);
        Ok(dense(graph, params, h, self.output, Some(self.output_bias)))
    }
}

struct Sample {
    tokens: Vec<f32>,
    prompt: Vec<u32>,
}

fn file_key(kind: Kind) -> &'static str {
    match kind {
        Kind::Image => "image",
        Kind::Video => "video",
        _ => "model",
    }
}

fn extensions(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Image => &["png", "jpg", "jpeg", "webp", "gif", "bmp"],
        Kind::Video => &["mp4", "mov", "m4v", "webm", "mkv", "avi"],
        _ => &["glb", "obj", "stl"],
    }
}

fn read(spec: &Spec, path: &Path) -> Result<Vec<f32>> {
    match spec.kind {
        Kind::Image => media::picture(path, spec.image_size),
        Kind::Video => media::video(path, spec.frames, spec.image_size),
        _ => media::voxels(path, spec.voxels),
    }
}

/// The files and prompts of the data: a folder (each file's name, with `-` and `_` as spaces, is its prompt) or JSONL.
fn listing(spec: &Spec, data: &Path) -> Result<Vec<(PathBuf, String)>> {
    if data.is_dir() {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(data)? {
            let path = entry?.path();
            let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
            if path.is_file() && extensions(spec.kind).contains(&ext.as_str()) {
                let prompt = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").replace(['-', '_'], " ");
                out.push((path, prompt));
            }
            ensure!(out.len() <= MAX_FILES, "the folder holds more than {MAX_FILES} files");
        }
        out.sort();
        ensure!(!out.is_empty(), "{} holds no {} files", data.display(), extensions(spec.kind).join(", "));
        return Ok(out);
    }
    let (rows, base) = jsonl(data)?;
    rows.iter()
        .enumerate()
        .map(|(n, r)| {
            Ok((
                resolve(&base, r.get(file_key(spec.kind)))
                    .with_context(|| format!("line {} has no {}", n + 1, file_key(spec.kind)))?,
                text_of(r.get("text")),
            ))
        })
        .collect()
}

pub(super) fn train(job: &Job, cancel: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<()> {
    let spec = &job.spec;
    let files = listing(spec, &job.data)?;
    let texts: Vec<String> = files.iter().map(|(_, t)| t.clone()).filter(|t| !t.is_empty()).collect();
    let texts = if texts.is_empty() { vec![String::from("a")] } else { texts };
    let (tok, keys) = tokenizer(&job.tokenizer, &texts, spec.vocab.min(1024))?;
    let mut samples = Vec::with_capacity(files.len());
    for (path, text) in &files {
        let raw = read(spec, path).with_context(|| format!("cannot use {}", path.display()))?;
        let mut prompt = tok.encode(text, false);
        prompt.truncate(spec.context);
        samples.push(Sample { tokens: patchify(spec, &raw), prompt });
    }
    let mut rng = Rng(job.schedule.seed.max(1));
    let (model, mut params) = build(spec, tok.vocab_size(), &mut rng);
    let output = job.output.clone();
    let drop = spec.unconditional;
    fit(
        &mut params,
        &mut samples,
        &job.schedule,
        cancel,
        report,
        |graph, params, s, seed| {
            let mut r = Rng(seed | 1);
            // A point on the straight path from noise (t = 0) to the sample (t = 1); the target is the path's velocity.
            let t = r.uniform();
            let noise: Vec<f32> = (0..s.tokens.len()).map(|_| r.normal(1.0)).collect();
            let xt: Vec<f32> = noise.iter().zip(&s.tokens).map(|(n, x)| (1.0 - t) * n + t * x).collect();
            let target: Vec<f32> = noise.iter().zip(&s.tokens).map(|(n, x)| x - n).collect();
            let prompt: &[u32] = if r.uniform() < drop { &[] } else { &s.prompt };
            let v = model.velocity(graph, params, spec, &xt, t, prompt)?;
            Ok(graph.mse(v, target))
        },
        |params| save(&output, spec, params, &keys),
    )
}

pub(super) fn run(saved: &Saved, request: &Request) -> Result<Answer> {
    let spec = &saved.spec;
    let tok = saved.tokenizer()?;
    let (model, mut params) = build(spec, tok.vocab_size(), &mut Rng(1));
    saved.fill(&mut params)?;
    let mut prompt = tok.encode(&request.prompt, false);
    prompt.truncate(spec.context);
    let steps = if request.steps == 0 { 32 } else { request.steps.min(1000) };
    let guidance = if request.guidance > 0.0 { request.guidance } else { 2.0 };
    let (tokens, values) = layout(spec);
    let mut r = Rng(request.seed.max(1));
    let mut x: Vec<f32> = (0..tokens * values).map(|_| r.normal(1.0)).collect();
    for i in 0..steps {
        let t = i as f32 / steps as f32;
        let mut graph = Graph::new();
        let vc = model.velocity(&mut graph, &params, spec, &x, t, &prompt)?;
        let vc = graph.value(vc).to_vec();
        let v = if guidance != 1.0 && !prompt.is_empty() {
            let mut graph = Graph::new();
            let vu = model.velocity(&mut graph, &params, spec, &x, t, &[])?;
            vc.iter().zip(graph.value(vu)).map(|(c, u)| u + guidance * (c - u)).collect()
        } else {
            vc
        };
        let dt = 1.0 / steps as f32;
        x.iter_mut().zip(&v).for_each(|(a, b)| *a += dt * b);
    }
    let raw = unpatchify(spec, &x);
    let default = match spec.kind {
        Kind::Image => "generated.png",
        Kind::Video => "generated.gif",
        _ => "generated.glb",
    };
    let path = request.output.clone().unwrap_or_else(|| PathBuf::from(default));
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    let bytes = match (spec.kind, ext.as_str()) {
        (Kind::Image, "png") => media::png(&raw, spec.image_size)?,
        (Kind::Video, "gif") => media::movie(&raw, spec.frames, spec.image_size, false)?,
        (Kind::Video, "mp4") => media::movie(&raw, spec.frames, spec.image_size, true)?,
        (Kind::Shape, "glb") => media::glb(&raw, spec.voxels)?,
        (kind, other) => bail!(
            "a {} model writes {}, not .{other}",
            kind.name(),
            match kind {
                Kind::Image => ".png",
                Kind::Video => ".gif or .mp4",
                _ => ".glb",
            }
        ),
    };
    crate::config::write_atomic(&path, &bytes)?;
    Ok(Answer { text: None, labels: Vec::new(), file: Some(path) })
}
