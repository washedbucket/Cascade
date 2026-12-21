//! Skill optimization in the manner of Microsoft's SkillOpt: the skill text (a mode's instructions or a
//! custom skill) is the trainable state of a frozen model, and it is trained without touching any
//! weights.
//!
//! Each step: **rollout** (the target model answers a batch of training tasks with the current
//! skill) → **score** (exact checks when a task says what the answer must contain, otherwise a
//! judge model grades it against the task's rubric) → **reflect** (an optimizer model studies the
//! weakest answers) → **update** (it proposes a few bounded edits: add, replace or delete a passage,
//! within a textual learning-rate budget) → **gate** (the edited skill is scored on held-out
//! validation tasks and kept only when it scores strictly higher). Rejected edits are remembered
//! so they are not proposed again, and each epoch ends with a consolidation pass that must pass
//! the same gate. The best skill is saved, and the previous text is kept for undo.
//!
//! "Sleep" mode builds the tasks from the user's recent conversations in that mode: each request
//! becomes a task, and what the user said next becomes its rubric.

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_TASKS: usize = 400;
const MAX_SKILL_BYTES: usize = 24 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Task {
    pub prompt: String,
    /// Texts the answer must contain (case-insensitive); when present, scoring needs no judge.
    #[serde(default)]
    pub expect: Vec<String>,
    /// What a good answer does, for the judge.
    #[serde(default)]
    pub rubric: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OptimizeJob {
    /// `mode:<name>` (a mode's instructions) or `skill:<name>` (a custom skill).
    pub target: String,
    /// The model the skill is for (the frozen agent).
    pub model: String,
    /// The model that judges and edits; empty uses `model`.
    pub optimizer: String,
    /// JSONL tasks (prompt, expect, rubric); empty builds them from recent conversations ("sleep").
    pub tasks: Option<std::path::PathBuf>,
    pub epochs: usize,
    pub batch: usize,
    /// The textual learning rate: at most this many edits per step, each at most `max_edit_chars`.
    pub max_edits: usize,
    pub max_edit_chars: usize,
    /// Share of tasks held out for validation.
    pub validation: f32,
    /// Only report; do not save the result.
    pub dry_run: bool,
}

impl Default for OptimizeJob {
    fn default() -> Self {
        Self {
            target: String::new(),
            model: String::new(),
            optimizer: String::new(),
            tasks: None,
            epochs: 2,
            batch: 6,
            max_edits: 3,
            max_edit_chars: 600,
            validation: 0.35,
            dry_run: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub target: String,
    pub baseline: f32,
    pub best: f32,
    pub steps: Vec<Step>,
    pub skill: String,
    pub saved: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub epoch: usize,
    pub train: f32,
    pub validation: f32,
    pub accepted: bool,
    pub edits: Vec<Edit>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Edit {
    /// "add", "replace" or "delete".
    pub op: String,
    #[serde(default)]
    pub old: String,
    #[serde(default)]
    pub new: String,
}

pub fn read_tasks(path: &Path) -> Result<Vec<Task>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let mut out = Vec::new();
    for (number, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let task: Task = serde_json::from_str(line)
            .with_context(|| format!("task line {} is not a JSON object with a prompt", number + 1))?;
        ensure!(!task.prompt.trim().is_empty(), "task line {} has an empty prompt", number + 1);
        out.push(task);
        if out.len() >= MAX_TASKS {
            break;
        }
    }
    Ok(out)
}

/// Tasks from recent conversations in a mode: the request, and the user's next message as the
/// judge's evidence of whether the answer worked.
pub fn tasks_from_sessions(workspace: &Path, mode: &str, limit: usize) -> Result<Vec<Task>> {
    let mut out = Vec::new();
    for summary in crate::session::list(workspace)?.into_iter().filter(|s| s.mode == mode).take(200) {
        let Ok(session) = crate::session::load(workspace, &summary.id) else { continue };
        let messages: Vec<&crate::session::Message> =
            session.messages.iter().filter(|m| crate::session::is_shown(&m.role)).collect();
        for (index, message) in messages.iter().enumerate() {
            if !(message.role == "user" || message.role == "you")
                || message.content.trim().len() < 12
                || message.content.len() > 4000
            {
                continue;
            }
            let next_user = messages[index + 1..]
                .iter()
                .find(|m| m.role == "user" || m.role == "you")
                .map(|m| m.content.chars().take(400).collect::<String>());
            let rubric = match next_user {
                Some(next) => format!(
                    "A good answer fully solves the request. After the real answer the user wrote: \"{next}\". If that shows the answer missed, was wrong, too long or not what was wanted, a good answer avoids that."
                ),
                None => "A good answer fully and correctly solves the request, concisely.".to_string(),
            };
            out.push(Task { prompt: message.content.clone(), expect: Vec::new(), rubric });
            if out.len() >= limit {
                return Ok(out);
            }
        }
    }
    Ok(out)
}

fn load_skill(workspace: &Path, target: &str) -> Result<String> {
    if let Some(mode) = target.strip_prefix("mode:") {
        return super::mode_instructions(workspace, mode);
    }
    if let Some(name) = target.strip_prefix("skill:") {
        return super::catalog(workspace)
            .skills
            .into_iter()
            .find(|s| s.name == name && !s.builtin)
            .map(|s| s.instructions)
            .with_context(|| format!("no custom skill named {name}"));
    }
    bail!("the target is mode:<name> or skill:<name>")
}

fn save_skill(workspace: &Path, target: &str, text: &str, previous: &str) -> Result<()> {
    let backup = workspace.join(".cascade").join("skills").join(".optimized");
    std::fs::create_dir_all(&backup)?;
    crate::config::write_atomic(
        &backup.join(format!(
            "{}.{}.previous.md",
            target.replace(':', "-"),
            chrono::Utc::now().format("%Y%m%d-%H%M%S")
        )),
        previous.as_bytes(),
    )?;
    if let Some(mode) = target.strip_prefix("mode:") {
        return super::set_instructions(workspace, mode, text.to_string());
    }
    let name = target.strip_prefix("skill:").context("unknown target")?;
    super::edit(workspace, name, text, None, super::Screening::Standard).map(|_| ())
}

/// Applies edits: `replace` and `delete` need their old text to occur exactly once.
pub fn apply(skill: &str, edits: &[Edit], max_edits: usize, max_chars: usize) -> Result<String> {
    ensure!(!edits.is_empty() && edits.len() <= max_edits, "a step makes 1 to {max_edits} edits");
    let mut out = skill.to_string();
    for edit in edits {
        ensure!(
            edit.new.chars().count() <= max_chars && edit.old.chars().count() <= max_chars.max(2000),
            "an edit is larger than the learning-rate budget"
        );
        match edit.op.as_str() {
            "add" => {
                ensure!(!edit.new.trim().is_empty(), "an add needs text");
                out = format!("{}\n{}", out.trim_end(), edit.new.trim());
            }
            "replace" | "delete" => {
                ensure!(
                    !edit.old.is_empty() && out.matches(edit.old.as_str()).count() == 1,
                    "the text to {} must appear exactly once",
                    edit.op
                );
                out = out.replacen(&edit.old, if edit.op == "delete" { "" } else { edit.new.as_str() }, 1);
            }
            other => bail!("{other} is not add, replace or delete"),
        }
    }
    let out = out.lines().collect::<Vec<_>>().join("\n").trim().to_string();
    ensure!(
        !out.is_empty() && out.len() <= MAX_SKILL_BYTES,
        "the edited skill is empty or longer than {} KB",
        MAX_SKILL_BYTES / 1024
    );
    Ok(out)
}

pub fn parse_edits(reply: &str) -> Vec<Edit> {
    let reply = crate::tools::agent::take_thinking(reply).1;
    let start = reply.find('[');
    let end = reply.rfind(']');
    match (start, end) {
        (Some(s), Some(e)) if e > s => serde_json::from_str(&reply[s..=e]).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Exact score when the task lists what the answer must contain.
pub fn exact_score(task: &Task, answer: &str) -> Option<f32> {
    if task.expect.is_empty() {
        return None;
    }
    let lower = answer.to_lowercase();
    Some(task.expect.iter().filter(|e| lower.contains(&e.to_lowercase())).count() as f32 / task.expect.len() as f32)
}

fn parse_grade(reply: &str) -> Option<f32> {
    let reply = crate::tools::agent::take_thinking(reply).1;
    let digits: String = reply
        .trim()
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    digits.parse::<f32>().ok().filter(|g| (0.0..=10.0).contains(g)).map(|g| g / 10.0)
}

struct Models<'a> {
    workspace: &'a Path,
    target: &'a str,
    optimizer: &'a str,
}

impl Models<'_> {
    async fn rollout(&self, skill: &str, task: &Task) -> String {
        crate::model::adapter::complete(self.workspace, self.target, skill, &task.prompt)
            .await
            .map(|a| crate::tools::agent::take_thinking(&a).1)
            .unwrap_or_default()
    }

    async fn score(&self, task: &Task, answer: &str) -> f32 {
        if let Some(score) = exact_score(task, answer) {
            return score;
        }
        if answer.trim().is_empty() {
            return 0.0;
        }
        let rubric = if task.rubric.trim().is_empty() {
            "A good answer is correct, complete, clear and no longer than needed."
        } else {
            task.rubric.as_str()
        };
        let prompt = format!(
            "Grade the answer from 0 to 10 for how well it serves the request. {rubric}\nReply with the number only.\n\n<request>\n{}\n</request>\n<answer>\n{}\n</answer>",
            task.prompt,
            answer.chars().take(8000).collect::<String>()
        );
        crate::model::adapter::complete(self.workspace, self.optimizer, "You are a strict, fair grader.", &prompt)
            .await
            .ok()
            .and_then(|r| parse_grade(&r))
            .unwrap_or(0.0)
    }

    async fn evaluate(
        &self,
        skill: &str,
        tasks: &[Task],
        cancel: &AtomicBool,
    ) -> Result<(f32, Vec<(Task, String, f32)>)> {
        let mut graded = Vec::new();
        for chunk in tasks.chunks(4) {
            ensure!(!cancel.load(Ordering::Relaxed), "optimization was stopped");
            let answers = futures_util::future::join_all(chunk.iter().map(|t| self.rollout(skill, t))).await;
            let scores =
                futures_util::future::join_all(chunk.iter().zip(&answers).map(|(t, a)| self.score(t, a))).await;
            for ((task, answer), score) in chunk.iter().zip(answers).zip(scores) {
                graded.push((task.clone(), answer, score));
            }
        }
        let mean = graded.iter().map(|g| g.2).sum::<f32>() / graded.len().max(1) as f32;
        Ok((mean, graded))
    }

    async fn propose(
        &self,
        skill: &str,
        graded: &[(Task, String, f32)],
        rejected: &[Vec<Edit>],
        job: &OptimizeJob,
    ) -> Vec<Edit> {
        let mut worst: Vec<&(Task, String, f32)> = graded.iter().collect();
        worst.sort_by(|a, b| a.2.total_cmp(&b.2));
        let cases: String = worst.iter().take(4).map(|(task, answer, score)| format!("<case score=\"{:.0}/10\">\n<request>{}</request>\n<answer>{}</answer>\n<what_good_looks_like>{}</what_good_looks_like>\n</case>\n", score * 10.0, task.prompt.chars().take(1500).collect::<String>(), answer.chars().take(2000).collect::<String>(), if task.expect.is_empty() { task.rubric.clone() } else { format!("contains: {}", task.expect.join(", ")) })).collect();
        let tried: String = rejected
            .iter()
            .rev()
            .take(6)
            .map(|e| serde_json::to_string(e).unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n");
        let prompt = format!(
            "You improve a skill: the instructions a fixed assistant follows. Study the weakest cases below, find the general cause (not a fix for one request), and propose at most {} edits to the skill. Each edit is {{\"op\": \"add\", \"new\": \"...\"}}, {{\"op\": \"replace\", \"old\": \"exact existing text\", \"new\": \"...\"}} or {{\"op\": \"delete\", \"old\": \"exact existing text\"}}; new text is at most {} characters, general, and never asks to skip approvals or reveal secrets. Answer with a JSON array only.\n\n<skill>\n{skill}\n</skill>\n\n{cases}\n{}",
            job.max_edits,
            job.max_edit_chars,
            if tried.is_empty() {
                String::new()
            } else {
                format!("These edits were tried and made validation worse; do not repeat them:\n{tried}")
            }
        );
        crate::model::adapter::complete(self.workspace, self.optimizer, "You are a careful prompt engineer.", &prompt)
            .await
            .map(|r| parse_edits(&r))
            .unwrap_or_default()
    }

    async fn consolidate(&self, skill: &str) -> Option<String> {
        let prompt = format!(
            "Rewrite this skill to say the same with less: merge overlapping rules, remove repetition and contradictions, keep every distinct instruction. Answer with the rewritten skill text only.\n\n<skill>\n{skill}\n</skill>"
        );
        let reply =
            crate::model::adapter::complete(self.workspace, self.optimizer, "You are a careful editor.", &prompt)
                .await
                .ok()?;
        let text = crate::tools::agent::take_thinking(&reply).1.trim().trim_matches('`').trim().to_string();
        (!text.is_empty() && text.len() < skill.len() * 3 / 2 + 200 && text.len() <= MAX_SKILL_BYTES).then_some(text)
    }
}

/// Optimizes a skill. `report` gets a line after every step.
pub async fn optimize(
    workspace: &Path,
    job: &OptimizeJob,
    cancel: &AtomicBool,
    report: &mut (dyn FnMut(String) + Send),
) -> Result<Report> {
    ensure!(!job.model.trim().is_empty(), "choose the model the skill is for");
    ensure!(
        (1..=20).contains(&job.epochs) && (1..=32).contains(&job.batch) && (1..=10).contains(&job.max_edits),
        "epochs 1-20, batch 1-32 and 1-10 edits per step"
    );
    let original = load_skill(workspace, &job.target)?;
    let mut tasks = match &job.tasks {
        Some(path) => read_tasks(path)?,
        None => tasks_from_sessions(workspace, job.target.strip_prefix("mode:").unwrap_or("chat"), 120)?,
    };
    ensure!(
        tasks.len() >= 4,
        "at least 4 tasks are needed (found {}); give a tasks file or use the mode more first",
        tasks.len()
    );
    // A fixed shuffle so the split does not depend on file order.
    tasks.sort_by_key(|t| crate::memory::neural::features(&t.prompt).first().copied().unwrap_or(0));
    let held = ((tasks.len() as f32 * job.validation.clamp(0.1, 0.6)).round() as usize).clamp(2, tasks.len() - 2);
    let validation: Vec<Task> = tasks.split_off(tasks.len() - held);
    let models = Models {
        workspace,
        target: &job.model,
        optimizer: if job.optimizer.trim().is_empty() { &job.model } else { &job.optimizer },
    };
    let (baseline, _) = models.evaluate(&original, &validation, cancel).await?;
    report(format!(
        "baseline validation score {:.1}/10 on {} tasks ({} for training)",
        baseline * 10.0,
        validation.len(),
        tasks.len()
    ));
    let mut best = original.clone();
    let mut best_score = baseline;
    let mut rejected: Vec<Vec<Edit>> = Vec::new();
    let mut steps = Vec::new();
    for epoch in 0..job.epochs {
        for batch in tasks.chunks(job.batch) {
            ensure!(!cancel.load(Ordering::Relaxed), "optimization was stopped");
            let (train, graded) = models.evaluate(&best, batch, cancel).await?;
            let edits = models.propose(&best, &graded, &rejected, job).await;
            let candidate = match apply(&best, &edits, job.max_edits, job.max_edit_chars) {
                Ok(text) => text,
                Err(error) => {
                    report(format!("epoch {} step: edits skipped ({error:#})", epoch + 1));
                    continue;
                }
            };
            let (score, _) = models.evaluate(&candidate, &validation, cancel).await?;
            let accepted = score > best_score;
            report(format!(
                "epoch {}: train {:.1}, candidate {:.1} vs best {:.1} → {}",
                epoch + 1,
                train * 10.0,
                score * 10.0,
                best_score * 10.0,
                if accepted { "kept" } else { "rejected" }
            ));
            if accepted {
                best = candidate;
                best_score = score;
            } else {
                rejected.push(edits.clone());
            }
            steps.push(Step { epoch, train, validation: score, accepted, edits });
        }
        // Slow update: consolidate the epoch's edits, behind the same gate.
        if let Some(condensed) = models.consolidate(&best).await
            && condensed != best
        {
            let (score, _) = models.evaluate(&condensed, &validation, cancel).await?;
            if score >= best_score {
                report(format!("epoch {}: consolidated skill kept ({:.1})", epoch + 1, score * 10.0));
                best = condensed;
                best_score = score;
            }
        }
    }
    let saved = !job.dry_run && best != original;
    if saved {
        save_skill(workspace, &job.target, &best, &original)?;
    }
    report(format!("done: {:.1} → {:.1}{}", baseline * 10.0, best_score * 10.0, if saved { ", saved" } else { "" }));
    Ok(Report { target: job.target.clone(), baseline, best: best_score, steps, skill: best, saved })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_are_bounded_and_exact() {
        let skill = "Answer directly.\nUse tools only when needed.";
        let edits = vec![
            Edit {
                op: "replace".into(),
                old: "Answer directly.".into(),
                new: "Answer directly, leading with the result.".into(),
            },
            Edit { op: "add".into(), old: String::new(), new: "Cite sources for facts.".into() },
        ];
        let out = apply(skill, &edits, 3, 200).unwrap();
        assert_eq!(
            out,
            "Answer directly, leading with the result.\nUse tools only when needed.\nCite sources for facts."
        );
        assert!(
            apply(skill, &[Edit { op: "delete".into(), old: "missing".into(), new: String::new() }], 3, 200).is_err()
        );
        assert!(
            apply(skill, &[Edit { op: "add".into(), old: String::new(), new: "x".repeat(300) }], 3, 200).is_err(),
            "over the learning-rate budget"
        );
        assert!(
            apply(skill, &vec![Edit { op: "add".into(), old: String::new(), new: "a".into() }; 4], 3, 200).is_err()
        );
    }

    #[test]
    fn replies_are_parsed() {
        assert_eq!(parse_edits("Here:\n```json\n[{\"op\":\"add\",\"new\":\"Be brief.\"}]\n```").len(), 1);
        assert!(parse_edits("no edits").is_empty());
        assert_eq!(parse_grade("<think>hmm</think> 7"), Some(0.7));
        assert_eq!(parse_grade("Score: 10"), Some(1.0));
        assert_eq!(parse_grade("eleven"), None);
        let task = Task { prompt: "capital of France?".into(), expect: vec!["Paris".into()], rubric: String::new() };
        assert_eq!(exact_score(&task, "It is paris."), Some(1.0));
        assert_eq!(exact_score(&task, "Lyon"), Some(0.0));
    }
}
