//! Distillation: teach a small local model (the student) from a stronger one (the teacher). The
//! teacher is any model Cascade can talk to: a model behind an API key (OpenAI, Anthropic, OpenRouter,
//! a custom endpoint) or a local GGUF model.
//!
//! 1. **Prompts.** From a file (one per line, or JSONL with prompt/messages), topped up with prompts
//!    the teacher writes itself about the given topics (self-instruct) until there are enough.
//! 2. **Responses.** The teacher answers every prompt; the pairs are saved as a JSONL dataset next to
//!    the output, so they can be reused or edited.
//! 3. **Logits** (local teacher with the student's tokenizer only). The teacher's top tokens and
//!    their probabilities are attached to every answer position, and the student learns the
//!    teacher's whole distribution (KL at a temperature, mixed with the text's cross entropy),
//!    which carries much more than the sampled text alone.
//! 4. **Training.** LoRA (a small adapter) or full fine-tuning of the student on that data.

use super::{FinetuneJob, LoraJob, Progress, Schedule, data};
use crate::engine::model::LoadedModel;
use crate::tools::agent::{Backend, Step, Turn};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const TOP_K: usize = 20;
const MAX_PROMPTS: usize = 20_000;
const API_PARALLEL: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DistillJob {
    /// The teacher: `provider:<id>:<model>` for an API model, `local:<id>` for a local model.
    pub teacher: String,
    /// The student GGUF model.
    pub student: PathBuf,
    /// Prompts to ask the teacher (one per line, or JSONL); optional when `topics` is given.
    pub prompts: Option<PathBuf>,
    /// What the teacher writes prompts about when the file has fewer than `count`.
    pub topics: String,
    pub count: usize,
    /// A system prompt for the teacher (the student learns its answers, not this prompt).
    pub system: String,
    pub output: PathBuf,
    /// "lora" or "full".
    pub method: String,
    pub rank: usize,
    /// Learn the teacher's distributions when the teacher is local and shares the tokenizer.
    pub logits: bool,
    pub schedule: Schedule,
}

impl Default for DistillJob {
    fn default() -> Self {
        Self {
            teacher: String::new(),
            student: PathBuf::new(),
            prompts: None,
            topics: String::new(),
            count: 200,
            system: String::new(),
            output: PathBuf::new(),
            method: "lora".into(),
            rank: 16,
            logits: true,
            schedule: Schedule { epochs: 2, ..Schedule::default() },
        }
    }
}

/// Reads prompts: plain text has one per line; JSONL lines give `prompt`, the first user message of
/// `messages`, or `text`.
pub fn read_prompts(path: &Path) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let jsonl = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("jsonl") || e.eq_ignore_ascii_case("json"));
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let prompt = if jsonl {
            let value: serde_json::Value = serde_json::from_str(line).context("a prompts line is not valid JSON")?;
            value["prompt"]
                .as_str()
                .or_else(|| {
                    value["messages"]
                        .as_array()
                        .and_then(|m| m.iter().find(|x| x["role"] == "user").and_then(|x| x["content"].as_str()))
                })
                .or(value["text"].as_str())
                .map(str::to_string)
        } else {
            Some(line.to_string())
        };
        if let Some(p) = prompt.filter(|p| !p.trim().is_empty()) {
            out.push(p);
        }
        if out.len() >= MAX_PROMPTS {
            break;
        }
    }
    Ok(out)
}

fn quiet(backend: Backend, max_tokens: usize) -> Backend {
    match backend {
        Backend::Local { path, mut settings } => {
            settings.max_tokens = max_tokens;
            settings.think = Some(false);
            Backend::Local { path, settings }
        }
        Backend::Provider { id, model, mut options } => {
            options.max_tokens = Some(max_tokens as u32);
            options.reasoning = None;
            Backend::Provider { id, model, options }
        }
    }
}

async fn ask(workspace: &Path, backend: &Backend, system: &str, prompt: &str) -> Result<String> {
    let mut turn = Turn::with_backend(workspace, backend.clone(), false, system, Vec::new(), prompt)?;
    match turn.advance().await? {
        Step::Reply(reply) => Ok(crate::tools::agent::take_thinking(&reply).1.trim().to_string()),
        _ => bail!("the teacher did not answer"),
    }
}

/// Parses the teacher's list of prompts: one per line, numbering and bullets removed.
pub fn parse_prompt_list(reply: &str) -> Vec<String> {
    reply
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ')' | '-' | '*' | '•'))
                .trim()
                .trim_matches('"')
                .to_string()
        })
        .filter(|l| l.split_whitespace().count() >= 3 && l.len() <= 2000)
        .collect()
}

async fn generate(
    workspace: &Path,
    job: &DistillJob,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(Progress),
) -> Result<Vec<(String, String)>> {
    let (backend, _) = crate::model::adapter::resolve(workspace, &job.teacher, false, crate::config::Effort::Medium)?;
    let local = matches!(backend, Backend::Local { .. });
    let mut prompts = match &job.prompts {
        Some(path) => read_prompts(path)?,
        None => Vec::new(),
    };
    let wanted = job.count.clamp(1, MAX_PROMPTS);
    let note = |step: usize, total: usize, note: String| Progress {
        epoch: 0,
        step,
        total,
        loss: f32::NAN,
        grad_norm: 0.0,
        tokens_per_second: 0.0,
        trainable: 0,
        note,
    };
    // Self-instruct: the teacher writes the missing prompts.
    let mut attempts = 0;
    while prompts.len() < wanted && !job.topics.trim().is_empty() && attempts < wanted / 10 + 5 {
        attempts += 1;
        ensure!(!cancel.load(Ordering::Relaxed), "distillation was stopped");
        let batch = (wanted - prompts.len()).min(20);
        let ask_for = format!(
            "Write {batch} varied, realistic requests a user might send to an assistant about: {}. Mix easy and hard ones, short and long, questions and tasks; no two alike and none of these: {}. One per line, no numbering, nothing else.",
            job.topics.trim(),
            prompts
                .iter()
                .rev()
                .take(10)
                .map(|p| p.chars().take(60).collect::<String>())
                .collect::<Vec<_>>()
                .join(" | ")
        );
        let reply = quiet(backend.clone(), 2000);
        for prompt in parse_prompt_list(&ask(workspace, &reply, "", &ask_for).await?) {
            if prompts.len() < wanted && !prompts.iter().any(|p| p.eq_ignore_ascii_case(&prompt)) {
                prompts.push(prompt);
            }
        }
        report(note(prompts.len(), wanted, format!("teacher wrote {} of {wanted} prompts", prompts.len())));
    }
    ensure!(!prompts.is_empty(), "there are no prompts: give a prompts file or topics for the teacher to write about");
    prompts.truncate(wanted);
    let answerer = quiet(backend, job.schedule.max_len.max(256) * 3);
    let total = prompts.len();
    let mut pairs = Vec::with_capacity(total);
    let parallel = if local { 1 } else { API_PARALLEL };
    for chunk in prompts.chunks(parallel) {
        ensure!(!cancel.load(Ordering::Relaxed), "distillation was stopped; {} answers were collected", pairs.len());
        let answers =
            futures_util::future::join_all(chunk.iter().map(|p| ask(workspace, &answerer, &job.system, p))).await;
        for (prompt, answer) in chunk.iter().zip(answers) {
            match answer {
                Ok(text) if !text.is_empty() => pairs.push((prompt.clone(), text)),
                _ => {}
            }
        }
        report(note(pairs.len(), total, format!("teacher answered {} of {total}", pairs.len())));
    }
    ensure!(!pairs.is_empty(), "the teacher answered none of the prompts");
    Ok(pairs)
}

fn write_dataset(path: &Path, pairs: &[(String, String)]) -> Result<()> {
    let mut text = String::new();
    for (prompt, answer) in pairs {
        text.push_str(&serde_json::json!({"messages": [{"role": "user", "content": prompt}, {"role": "assistant", "content": answer}]}).to_string());
        text.push('\n');
    }
    crate::config::write_atomic(path, text.as_bytes())
}

/// Whether two models tokenize the same way, so the teacher's token distributions mean something
/// to the student.
pub fn same_tokenizer(a: &LoadedModel, b: &LoadedModel) -> bool {
    let (ta, tb) = (&a.tokenizer, &b.tokenizer);
    let n = ta.vocab_size();
    n == tb.vocab_size()
        && (0..n).step_by((n / 4000).max(1)).all(|id| ta.token_text(id as u32) == tb.token_text(id as u32))
}

/// Keeps the `k` most likely tokens of a probability row.
pub fn top_k(logits: &[f32], k: usize) -> Vec<(u32, f32)> {
    let peak = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let total: f32 = logits.iter().map(|v| (v - peak).exp()).sum();
    let mut best: Vec<(u32, f32)> = Vec::with_capacity(k + 1);
    for (id, v) in logits.iter().enumerate() {
        if best.len() < k || *v > best[best.len() - 1].1 {
            let at = best.partition_point(|(_, x)| x >= v);
            best.insert(at, (id as u32, *v));
            best.truncate(k);
        }
    }
    best.into_iter().map(|(id, v)| (id, (v - peak).exp() / total)).collect()
}

/// Attaches the teacher's top-k distributions to every answer position of the samples.
fn attach_teacher(
    teacher_path: &Path,
    student: &LoadedModel,
    samples: &mut [data::Sample],
    cancel: &AtomicBool,
    report: &mut dyn FnMut(Progress),
) -> Result<bool> {
    let teacher = LoadedModel::open(teacher_path)?;
    if !same_tokenizer(&teacher, student) {
        return Ok(false);
    }
    let recipe = match &teacher.recipe {
        Some(recipe) => recipe.clone(),
        None => crate::engine::recipe::Recipe::from_gguf(&crate::engine::model::open_source(teacher_path)?.0)?,
    };
    let net = super::net::from_model(&teacher, &recipe)?;
    let total = samples.len();
    for (index, sample) in samples.iter_mut().enumerate() {
        ensure!(!cancel.load(Ordering::Relaxed), "distillation was stopped");
        let mut graph = super::grad::Graph::new();
        let logits = net.forward(&mut graph, &[], &sample.ids)?;
        let values = graph.value(logits);
        let vocab = values.len() / sample.ids.len().max(1);
        sample.soft = sample
            .targets
            .iter()
            .enumerate()
            .map(
                |(t, target)| {
                    if target.is_some() { top_k(&values[t * vocab..(t + 1) * vocab], TOP_K) } else { Vec::new() }
                },
            )
            .collect();
        if index % 8 == 0 {
            report(Progress {
                epoch: 0,
                step: index + 1,
                total,
                loss: f32::NAN,
                grad_norm: 0.0,
                tokens_per_second: 0.0,
                trainable: 0,
                note: format!("teacher distributions for {} of {total} samples", index + 1),
            });
        }
    }
    Ok(true)
}

/// Runs a whole distillation: prompts, teacher answers, optional teacher distributions, training.
/// Returns the trained adapter or model.
pub fn distill(
    workspace: &Path,
    job: &DistillJob,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(Progress),
) -> Result<PathBuf> {
    ensure!(!job.teacher.trim().is_empty(), "choose a teacher model");
    ensure!(job.student.is_file(), "the student model {} does not exist", job.student.display());
    ensure!(!job.output.as_os_str().is_empty() && job.output != job.student, "the result must go to a new file");
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let pairs = runtime.block_on(crate::network::firewall::within(
        crate::network::firewall::Part::Models,
        generate(workspace, job, cancel, report),
    ))?;
    drop(runtime);
    let dataset = job.output.with_extension("distill.jsonl");
    write_dataset(&dataset, &pairs)?;
    let teacher_path = job
        .teacher
        .strip_prefix("local:")
        .and_then(|id| crate::model::adapter::local_models(workspace).into_iter().find(|m| m.id == id))
        .map(|m| m.path);
    let use_logits = job.logits && teacher_path.is_some();
    let mut taught = false;
    let mut enrich = |student: &LoadedModel, samples: &mut [data::Sample]| -> Result<()> {
        if let (true, Some(path)) = (use_logits, teacher_path.as_deref()) {
            taught = attach_teacher(path, student, samples, cancel, report)?;
        }
        Ok(())
    };
    let mut silent = |_: Progress| {};
    let result = match job.method.as_str() {
        "full" => super::finetune_with(
            &FinetuneJob {
                model: job.student.clone(),
                data: dataset.clone(),
                output: job.output.clone(),
                targets: Vec::new(),
                store: "f16".into(),
                schedule: job.schedule.clone(),
            },
            cancel,
            &mut silent,
            &mut enrich,
        ),
        _ => super::lora_with(
            &LoraJob {
                model: job.student.clone(),
                data: dataset.clone(),
                output: job.output.clone(),
                rank: job.rank.clamp(1, 256),
                alpha: job.rank.clamp(1, 256) as f32 * 2.0,
                targets: LoraJob::default_targets(),
                schedule: job.schedule.clone(),
                method: if job.method == "lora" { super::AdapterMethod::Lora } else { super::AdapterMethod::Cascade },
            },
            cancel,
            &mut silent,
            &mut enrich,
        ),
    };
    let _ = taught;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_lists_and_files_are_read() {
        let list = parse_prompt_list(
            "1. How do I reverse a list in Python?\n- Explain the borrow checker simply\nok\n3) \"Write a haiku about cascade please\"",
        );
        assert_eq!(
            list,
            vec![
                "How do I reverse a list in Python?",
                "Explain the borrow checker simply",
                "Write a haiku about cascade please"
            ]
        );
        let dir = extras::tmp::tempdir().unwrap();
        let jsonl = dir.path().join("p.jsonl");
        std::fs::write(&jsonl, "{\"prompt\": \"first\"}\n{\"messages\": [{\"role\": \"system\", \"content\": \"s\"}, {\"role\": \"user\", \"content\": \"second\"}]}\n").unwrap();
        assert_eq!(read_prompts(&jsonl).unwrap(), vec!["first", "second"]);
        let txt = dir.path().join("p.txt");
        std::fs::write(&txt, "one\n\ntwo\n").unwrap();
        assert_eq!(read_prompts(&txt).unwrap(), vec!["one", "two"]);
    }

    #[test]
    fn top_k_keeps_the_most_likely_tokens() {
        let logits = [0.0, 3.0, 1.0, 5.0, -2.0];
        let best = top_k(&logits, 2);
        assert_eq!(best.iter().map(|(id, _)| *id).collect::<Vec<_>>(), vec![3, 1]);
        assert!(best[0].1 > best[1].1 && best[0].1 < 1.0);
    }

    #[test]
    fn distillation_loss_moves_the_student_towards_the_teacher() {
        use super::super::grad::{Graph, Param};
        // One position, four tokens; the teacher prefers token 2, the text says token 1.
        let teacher = vec![vec![(2u32, 0.7f32), (1, 0.3)]];
        let mut logits = vec![0.0f32, 0.0, 0.0, 0.0];
        let loss_at = |logits: &[f32]| {
            let params = vec![Param::new("logits", 1, 4, logits.to_vec())];
            let mut graph = Graph::new();
            let v = graph.param(0, &params[0]);
            let loss = graph.distill(v, &[Some(1)], &teacher, 2.0, 0.8);
            let value = graph.value(loss)[0];
            graph.backward(loss, &params).unwrap();
            (value, params[0].gradient())
        };
        let (first, _) = loss_at(&logits);
        for _ in 0..200 {
            let (_, grad) = loss_at(&logits);
            for (l, g) in logits.iter_mut().zip(grad) {
                *l -= 0.5 * g;
            }
        }
        assert!(logits[2] > logits[0] && logits[1] > logits[0] && logits[2] > logits[3], "{logits:?}");
        assert!(loss_at(&logits).0 < first);
    }
}
