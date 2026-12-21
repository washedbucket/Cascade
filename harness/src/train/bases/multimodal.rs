//! Vision, audio and omni models: encoders turn a picture's patches and a sound's log-mel frames into tokens, a
//! projector maps them into the language model's width, and a causal transformer reads them in front of the text and
//! writes the answer. The vision base has the picture encoder, the audio base the sound encoder, omni both.
//!
//! Data: JSONL lines such as `{"image": "cat.png", "prompt": "What is this?", "text": "A cat on a sofa."}`,
//! `{"audio": "hello.wav", "text": "hello there"}` or, for omni, any of the two together. Paths are relative to the
//! data file. Only the `text` is learned; the prompt is context.

use super::media::{self, FRAMES_PER_TOKEN, MELS};
use super::{
    Answer, Builder, Job, Kind, Request, Saved, Spec, Stack, dense, fit, jsonl, p, positions, resolve, save, text_of,
    tokenizer, unary_gelu,
};
use crate::train::grad::{Graph, Param, V};
use crate::train::{Progress, Rng};
use anyhow::{Context, Result, ensure};
use std::path::Path;
use std::sync::atomic::AtomicBool;

struct Encoder {
    patch: usize,
    bias: usize,
    positions: usize,
    stack: Stack,
    up: usize,
    down: usize,
}

impl Encoder {
    fn new(b: &mut Builder<'_>, name: &str, input: usize, tokens: usize, spec: &Spec) -> Self {
        let e = spec.encoder_width;
        Self {
            patch: b.matrix(&format!("{name}.patch.weight"), e, input, 0.02),
            bias: b.zeros(&format!("{name}.patch.bias"), 1, e),
            positions: b.matrix(&format!("{name}.position_embd.weight"), tokens, e, 0.02),
            stack: Stack::new(b, &format!("{name}.blk"), e, spec.encoder_layers, spec.heads, 4 * e, false),
            up: b.matrix(&format!("{name}.proj.0.weight"), spec.width, e, 0.02),
            down: b.matrix(&format!("{name}.proj.2.weight"), spec.width, spec.width, 0.02),
        }
    }

    /// Tokens (`rows x input`) in, rows in the language model's width out.
    fn forward(&self, graph: &mut Graph<'_>, params: &[Param], rows: usize, values: &[f32]) -> Result<V> {
        let input = values.len() / rows;
        let x = graph.constant(rows, input, values.to_vec());
        let x = dense(graph, params, x, self.patch, Some(self.bias));
        let pos = positions(graph, params, self.positions, rows)?;
        let x = graph.add(x, pos);
        let h = self.stack.forward(graph, params, x);
        let h = dense(graph, params, h, self.up, None);
        let h = unary_gelu(graph, h);
        Ok(dense(graph, params, h, self.down, None))
    }
}

struct Model {
    vision: Option<Encoder>,
    audio: Option<Encoder>,
    embed: usize,
    positions: usize,
    stack: Stack,
    output: usize,
}

/// Picture patches as rows: each row is one `patch x patch` square, RGB interleaved.
fn patches(pixels: &[f32], size: usize, patch: usize) -> Vec<f32> {
    let per = size / patch;
    let mut out = Vec::with_capacity(pixels.len());
    for py in 0..per {
        for px in 0..per {
            for y in 0..patch {
                for x in 0..patch {
                    let at = ((py * patch + y) * size + px * patch + x) * 3;
                    out.extend_from_slice(&pixels[at..at + 3]);
                }
            }
        }
    }
    out
}

fn picture_tokens(spec: &Spec) -> usize {
    (spec.image_size / spec.patch).pow(2)
}

fn sound_tokens(spec: &Spec) -> usize {
    let frames = (spec.audio_seconds * media::RATE as f32 / 160.0).round() as usize;
    frames.div_ceil(FRAMES_PER_TOKEN)
}

fn build(spec: &Spec, vocab: usize, rng: &mut Rng) -> (Model, Vec<Param>) {
    let mut b = Builder::new(rng);
    let vision = matches!(spec.kind, Kind::Vision | Kind::Omni)
        .then(|| Encoder::new(&mut b, "v", 3 * spec.patch * spec.patch, picture_tokens(spec), spec));
    let audio = matches!(spec.kind, Kind::Audio | Kind::Omni)
        .then(|| Encoder::new(&mut b, "a", MELS * FRAMES_PER_TOKEN, sound_tokens(spec), spec));
    let prefix = vision.as_ref().map_or(0, |_| picture_tokens(spec)) + audio.as_ref().map_or(0, |_| sound_tokens(spec));
    let embed = b.matrix("token_embd.weight", vocab, spec.width, 0.02);
    let positions = b.matrix("position_embd.weight", prefix + spec.context, spec.width, 0.02);
    let stack = Stack::new(&mut b, "blk", spec.width, spec.layers, spec.heads, spec.feed_forward, true);
    let output = b.matrix("output.weight", vocab, spec.width, 0.02);
    (Model { vision, audio, embed, positions, stack, output }, b.params)
}

struct Sample {
    picture: Option<Vec<f32>>,
    sound: Option<Vec<f32>>,
    /// Prompt and answer tokens, the answer ending with the end token.
    ids: Vec<u32>,
    /// Where the answer starts in `ids`.
    answer: usize,
}

impl Model {
    /// Logits for every row: the encoders' tokens, then the text.
    fn logits(&self, graph: &mut Graph<'_>, params: &[Param], spec: &Spec, s: &Sample) -> Result<(V, usize)> {
        let mut parts = Vec::new();
        if let (Some(e), Some(px)) = (&self.vision, &s.picture) {
            parts.push(e.forward(graph, params, picture_tokens(spec), &patches(px, spec.image_size, spec.patch))?);
        }
        if let (Some(e), Some(mel)) = (&self.audio, &s.sound) {
            parts.push(e.forward(graph, params, sound_tokens(spec), mel)?);
        }
        let prefix: usize = parts.iter().map(|v| graph.shape(*v).0).sum();
        if !s.ids.is_empty() {
            let table = p(graph, params, self.embed);
            parts.push(graph.gather(table, &s.ids));
        }
        ensure!(!parts.is_empty(), "the sample has nothing to read");
        let x = graph.stack(&parts);
        let rows = graph.shape(x).0;
        let pos = positions(graph, params, self.positions, rows)?;
        let x = graph.add(x, pos);
        let h = self.stack.forward(graph, params, x);
        Ok((dense(graph, params, h, self.output, None), prefix))
    }
}

fn read_sample(
    spec: &Spec,
    base: &Path,
    row: &serde_json::Map<String, serde_json::Value>,
    tok: &crate::engine::tokenizer::Tokenizer,
    end: u32,
) -> Result<Sample> {
    let picture = match resolve(base, row.get("image")) {
        Some(path) if matches!(spec.kind, Kind::Vision | Kind::Omni) => Some(media::picture(&path, spec.image_size)?),
        _ => None,
    };
    let sound = match resolve(base, row.get("audio")) {
        Some(path) if matches!(spec.kind, Kind::Audio | Kind::Omni) => Some(media::sound(&path, spec.audio_seconds)?),
        _ => None,
    };
    let mut ids = tok.encode(&text_of(row.get("prompt")), false);
    let answer = ids.len();
    ids.extend(tok.encode(&text_of(row.get("text")), false));
    ids.push(end);
    ids.truncate(spec.context);
    Ok(Sample { picture, sound, ids, answer })
}

fn end_token(tok: &crate::engine::tokenizer::Tokenizer) -> Result<u32> {
    tok.eos()
        .or_else(|| tok.token_id("</s>"))
        .or_else(|| tok.token_id("<|endoftext|>"))
        .context("the tokenizer has no end-of-text token")
}

pub(super) fn train(job: &Job, cancel: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<()> {
    let spec = &job.spec;
    let (rows, base) = jsonl(&job.data)?;
    let texts: Vec<String> = rows
        .iter()
        .flat_map(|r| [text_of(r.get("prompt")), text_of(r.get("text"))])
        .filter(|t| !t.is_empty())
        .collect();
    let (tok, keys) = tokenizer(&job.tokenizer, &texts, spec.vocab)?;
    let end = end_token(&tok)?;
    let mut samples = Vec::with_capacity(rows.len());
    for (n, row) in rows.iter().enumerate() {
        let s = read_sample(spec, &base, row, &tok, end).with_context(|| format!("line {}", n + 1))?;
        if s.answer < s.ids.len() {
            samples.push(s);
        }
    }
    let mut rng = Rng(job.schedule.seed.max(1));
    let (model, mut params) = build(spec, tok.vocab_size(), &mut rng);
    let output = job.output.clone();
    fit(
        &mut params,
        &mut samples,
        &job.schedule,
        cancel,
        report,
        |graph, params, s, _| {
            let (logits, prefix) = model.logits(graph, params, spec, s)?;
            let rows = graph.shape(logits).0;
            // Row r predicts the next row's token; only answer tokens (and the end) are learned.
            let targets: Vec<Option<u32>> = (0..rows)
                .map(|r| {
                    let next = (r + 1).checked_sub(prefix)?;
                    (next >= s.answer && next < s.ids.len()).then(|| s.ids[next])
                })
                .collect();
            Ok(graph.cross_entropy(logits, &targets))
        },
        |params| save(&output, spec, params, &keys),
    )
}

pub(super) fn run(saved: &Saved, request: &Request) -> Result<Answer> {
    let spec = &saved.spec;
    let tok = saved.tokenizer()?;
    let end = end_token(&tok)?;
    let (model, mut params) = build(spec, tok.vocab_size(), &mut Rng(1));
    saved.fill(&mut params)?;
    let picture = match &request.image {
        Some(path) => {
            ensure!(model.vision.is_some(), "this model does not see pictures");
            Some(media::picture(path, spec.image_size)?)
        }
        None => None,
    };
    let sound = match &request.audio {
        Some(path) => {
            ensure!(model.audio.is_some(), "this model does not hear sound");
            Some(media::sound(path, spec.audio_seconds)?)
        }
        None => None,
    };
    let mut ids = tok.encode(&request.prompt, false);
    let start = ids.len();
    let limit = if request.max_tokens == 0 { 128 } else { request.max_tokens }.min(spec.context.saturating_sub(start));
    for _ in 0..limit {
        let s = Sample { picture: picture.clone(), sound: sound.clone(), ids: ids.clone(), answer: start };
        let mut graph = Graph::new();
        let (logits, _) = model.logits(&mut graph, &params, spec, &s)?;
        let (rows, cols) = graph.shape(logits);
        let last = &graph.value(logits)[(rows - 1) * cols..];
        let best = last.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(i, _)| i as u32).unwrap_or(end);
        if best == end {
            break;
        }
        ids.push(best);
    }
    Ok(Answer { text: Some(tok.decode(&ids[start..])), labels: Vec::new(), file: None })
}
