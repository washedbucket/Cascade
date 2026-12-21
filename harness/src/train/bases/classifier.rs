//! Classifiers and decision models: a bidirectional transformer reads text tokens, or one token per number of a row
//! (each number scales its feature's learned vector, as in FT-Transformer), pools them and picks a label.
//!
//! Data: JSONL lines such as `{"text": "refund my order", "label": "billing"}` or
//! `{"features": {"age": 41, "income": 3.2, "member": true}, "label": "approve"}` (an array of numbers works too).

use super::{
    Answer, Builder, Job, Request, Saved, Spec, Stack, dense, fit, jsonl, p, positions, save, softmax, text_of,
    tokenizer,
};
use crate::engine::gguf::Value;
use crate::train::grad::{Graph, Param, V};
use crate::train::{Progress, Rng};
use anyhow::{Context, Result, bail, ensure};
use std::sync::atomic::AtomicBool;

const MAX_LABELS: usize = 4096;
const MAX_FEATURES: usize = 1024;

enum Input {
    Text(Vec<u32>),
    Numbers(Vec<f32>),
}

struct Sample {
    input: Input,
    label: u32,
}

struct Model {
    /// Token embeddings (text) or per-feature vectors and offsets (numbers).
    embed: usize,
    offsets: Option<usize>,
    positions: Option<usize>,
    stack: Stack,
    head: usize,
    bias: usize,
}

fn build(spec: &Spec, vocab: usize, features: usize, labels: usize, rng: &mut Rng) -> (Model, Vec<Param>) {
    let mut b = Builder::new(rng);
    let w = spec.width;
    let (embed, offsets, positions) = if features > 0 {
        (
            b.matrix("feature_embd.weight", features, w, 0.02),
            Some(b.matrix("feature_offset.weight", features, w, 0.02)),
            None,
        )
    } else {
        (
            b.matrix("token_embd.weight", vocab, w, 0.02),
            None,
            Some(b.matrix("position_embd.weight", spec.context, w, 0.02)),
        )
    };
    let stack = Stack::new(&mut b, "blk", w, spec.layers, spec.heads, spec.feed_forward, false);
    let head = b.matrix("cls.weight", labels, w, 0.02);
    let bias = b.zeros("cls.bias", 1, labels);
    (Model { embed, offsets, positions, stack, head, bias }, b.params)
}

impl Model {
    fn logits(&self, graph: &mut Graph<'_>, params: &[Param], input: &Input) -> Result<V> {
        let x = match input {
            Input::Text(ids) => {
                ensure!(!ids.is_empty(), "the text has no tokens");
                let table = p(graph, params, self.embed);
                let x = graph.gather(table, ids);
                let pos =
                    positions(graph, params, self.positions.context("this model reads numbers, not text")?, ids.len())?;
                graph.add(x, pos)
            }
            Input::Numbers(values) => {
                let offsets = self.offsets.context("this model reads text, not numbers")?;
                let ids: Vec<u32> = (0..values.len() as u32).collect();
                let table = p(graph, params, self.embed);
                let rows = graph.gather(table, &ids);
                let column = graph.constant(values.len(), 1, values.clone());
                let scaled = graph.mul_col(rows, column);
                let table = p(graph, params, offsets);
                let shift = graph.gather(table, &ids);
                graph.add(scaled, shift)
            }
        };
        let h = self.stack.forward(graph, params, x);
        let pooled = graph.mean_rows(h);
        Ok(dense(graph, params, pooled, self.head, Some(self.bias)))
    }
}

/// Feature names (from the first object) and a row's values in that order; booleans count as 0 and 1.
fn numbers(value: &serde_json::Value, names: &mut Vec<String>) -> Result<Vec<f32>> {
    let number = |v: &serde_json::Value| -> Result<f32> {
        match v {
            serde_json::Value::Number(n) => Ok(n.as_f64().unwrap_or(0.0) as f32),
            serde_json::Value::Bool(b) => Ok(f32::from(u8::from(*b))),
            serde_json::Value::Null => Ok(0.0),
            other => bail!("feature value {other} is not a number"),
        }
    };
    match value {
        serde_json::Value::Array(items) => {
            if names.is_empty() {
                *names = (0..items.len()).map(|i| format!("f{i}")).collect();
            }
            ensure!(items.len() == names.len(), "every row needs {} numbers", names.len());
            items.iter().map(number).collect()
        }
        serde_json::Value::Object(map) => {
            if names.is_empty() {
                *names = map.keys().cloned().collect();
                names.sort();
            }
            names.iter().map(|n| map.get(n).map(number).unwrap_or(Ok(0.0))).collect()
        }
        _ => bail!("features must be a JSON object or array"),
    }
}

pub(super) fn train(job: &Job, cancel: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<()> {
    let spec = &job.spec;
    let (rows, _) = jsonl(&job.data)?;
    let mut labels: Vec<String> = Vec::new();
    let mut label_of = |name: &str| -> Result<u32> {
        if let Some(i) = labels.iter().position(|l| l == name) {
            return Ok(i as u32);
        }
        ensure!(labels.len() < MAX_LABELS, "more than {MAX_LABELS} labels");
        labels.push(name.to_string());
        Ok(labels.len() as u32 - 1)
    };
    let numeric = rows[0].contains_key("features");
    let mut names = Vec::new();
    let mut raw: Vec<(serde_json::Value, String)> = Vec::new();
    for (n, row) in rows.iter().enumerate() {
        let label = match row.get("label") {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Number(x)) => x.to_string(),
            Some(serde_json::Value::Bool(b)) => b.to_string(),
            _ => bail!("line {} has no label", n + 1),
        };
        let input = if numeric {
            row.get("features").cloned().with_context(|| format!("line {} has no features", n + 1))?
        } else {
            serde_json::Value::String(text_of(row.get("text")))
        };
        raw.push((input, label));
    }
    let mut samples = Vec::with_capacity(raw.len());
    let mut extra: Vec<(String, Value)> = Vec::new();
    let (vocab, features) = if numeric {
        let mut values = Vec::with_capacity(raw.len());
        for (input, _) in &raw {
            values.push(numbers(input, &mut names)?);
        }
        ensure!((1..=MAX_FEATURES).contains(&names.len()), "a row has 1 to {MAX_FEATURES} features");
        // Standardize each feature so large and small numbers train alike; the statistics travel with the model.
        let count = values.len() as f32;
        let mean: Vec<f32> = (0..names.len()).map(|i| values.iter().map(|v| v[i]).sum::<f32>() / count).collect();
        let std: Vec<f32> = (0..names.len())
            .map(|i| (values.iter().map(|v| (v[i] - mean[i]).powi(2)).sum::<f32>() / count).sqrt().max(1e-6))
            .collect();
        for (v, (_, label)) in values.into_iter().zip(&raw) {
            let x = v.iter().enumerate().map(|(i, x)| (x - mean[i]) / std[i]).collect();
            samples.push(Sample { input: Input::Numbers(x), label: label_of(label)? });
        }
        extra.push(("cascade.classifier.features".into(), Value::String(serde_json::to_string(&names)?)));
        extra.push(("cascade.classifier.mean".into(), Value::String(serde_json::to_string(&mean)?)));
        extra.push(("cascade.classifier.std".into(), Value::String(serde_json::to_string(&std)?)));
        (0, names.len())
    } else {
        let texts: Vec<String> = raw.iter().map(|(t, _)| t.as_str().unwrap_or("").to_string()).collect();
        let (tok, keys) = tokenizer(&job.tokenizer, &texts, spec.vocab)?;
        for (text, (_, label)) in texts.iter().zip(&raw) {
            let mut ids = tok.encode(text, false);
            ids.truncate(spec.context);
            if ids.is_empty() {
                continue;
            }
            samples.push(Sample { input: Input::Text(ids), label: label_of(label)? });
        }
        extra.extend(keys);
        (tok.vocab_size(), 0)
    };
    ensure!(labels.len() >= 2, "a classifier needs at least two labels in the data");
    extra.push(("cascade.classifier.labels".into(), Value::String(serde_json::to_string(&labels)?)));
    let mut rng = Rng(job.schedule.seed.max(1));
    let (model, mut params) = build(spec, vocab, features, labels.len(), &mut rng);
    let output = job.output.clone();
    fit(
        &mut params,
        &mut samples,
        &job.schedule,
        cancel,
        report,
        |graph, params, sample, _| {
            let logits = model.logits(graph, params, &sample.input)?;
            Ok(graph.cross_entropy(logits, &[Some(sample.label)]))
        },
        |params| save(&output, spec, params, &extra),
    )
}

pub(super) fn run(saved: &Saved, request: &Request) -> Result<Answer> {
    let spec = &saved.spec;
    let labels: Vec<String> =
        serde_json::from_str(saved.text("cascade.classifier.labels").context("the model has no labels")?)?;
    let input = match saved.text("cascade.classifier.features") {
        Some(names) => {
            let mut names: Vec<String> = serde_json::from_str(names)?;
            let mean: Vec<f32> = serde_json::from_str(saved.text("cascade.classifier.mean").unwrap_or("[]"))?;
            let std: Vec<f32> = serde_json::from_str(saved.text("cascade.classifier.std").unwrap_or("[]"))?;
            let row = match &request.features {
                Some(v) => v.clone(),
                None => serde_json::from_str(&request.prompt)
                    .context("this model reads numbers: give them as a JSON object or array")?,
            };
            let values = numbers(&row, &mut names)?;
            ensure!(
                mean.len() == values.len() && std.len() == values.len(),
                "the model's feature statistics are missing"
            );
            Input::Numbers(values.iter().enumerate().map(|(i, x)| (x - mean[i]) / std[i]).collect())
        }
        None => {
            let mut ids = saved.tokenizer()?.encode(&request.prompt, false);
            ids.truncate(spec.context);
            ensure!(!ids.is_empty(), "give some text to classify");
            Input::Text(ids)
        }
    };
    let (vocab, features) = match &input {
        Input::Text(_) => (saved.tokenizer()?.vocab_size(), 0),
        Input::Numbers(v) => (0, v.len()),
    };
    let (model, mut params) = build(spec, vocab, features, labels.len(), &mut Rng(1));
    saved.fill(&mut params)?;
    let mut graph = Graph::new();
    let logits = model.logits(&mut graph, &params, &input)?;
    let probs = softmax(graph.value(logits));
    let mut out: Vec<(String, f32)> = labels.into_iter().zip(probs).collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ok(Answer { text: out.first().map(|(l, _)| l.clone()), labels: out, file: None })
}
