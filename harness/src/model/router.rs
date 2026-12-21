//! The Auto model: a router that picks, for every message, which of the user's models answers it,
//! like OpenRouter's auto router but over the models connected to Cascade (local models and the
//! user's own API keys). The router is itself a model the user chooses (a small local model or any
//! provider model, a custom endpoint included); without one, or when it fails, transparent rules
//! decide. A provider's own router (for example `openrouter/auto`) can also be picked directly as a
//! normal model.

use super::capability::Candidate;
use crate::tools::agent::{Backend, Step, Turn};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

/// The model reference that asks the router to choose.
pub const AUTO: &str = "auto";
const ROUTER_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_PROMPT_CHARS: usize = 4000;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RouterConfig {
    /// The model that decides: `local:<id>` or `provider:<id>:<model>`. Empty uses the rules only.
    pub model: String,
    /// The models it may pick from. Empty means every usable model.
    pub candidates: Vec<String>,
    /// What each model is good at, in the user's words, shown to the router.
    pub notes: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Choice {
    pub reference: String,
    pub reason: String,
    /// "router" when the router model decided, "rules" otherwise.
    pub by: &'static str,
}

/// What a message needs, read from its text and attachments.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Task {
    pub images: usize,
    pub code: bool,
    pub reasoning: bool,
    pub long: bool,
    pub simple: bool,
    pub tokens: usize,
}

const CODE_WORDS: [&str; 18] = [
    "```",
    "fn ",
    "def ",
    "class ",
    "function",
    "compile",
    "stack trace",
    "traceback",
    "bug",
    "refactor",
    "unit test",
    "regex",
    "sql",
    "typescript",
    "python",
    "rust",
    "javascript",
    "kod",
];
const REASONING_WORDS: [&str; 14] = [
    "prove",
    "proof",
    "step by step",
    "derive",
    "calculate",
    "solve",
    "optimi",
    "why does",
    "compare",
    "trade-off",
    "integral",
    "equation",
    "kanıtla",
    "hesapla",
];

pub fn analyze(prompt: &str, images: usize, mode: &str) -> Task {
    let lower = prompt.to_lowercase();
    let tokens = crate::context::tokens(prompt);
    let code = mode == "code" || CODE_WORDS.iter().any(|w| lower.contains(w));
    let reasoning = REASONING_WORDS.iter().any(|w| lower.contains(w)) || lower.matches('?').count() >= 3;
    Task {
        images,
        code,
        reasoning,
        long: tokens > 12_000,
        simple: tokens < 40 && !code && !reasoning && images == 0,
        tokens,
    }
}

/// The models the router may pick from.
pub fn candidates(workspace: &Path, config: &RouterConfig) -> Vec<Candidate> {
    let all = super::adapter::catalog(workspace);
    if config.candidates.is_empty() {
        return all;
    }
    all.into_iter().filter(|c| config.candidates.contains(&c.reference)).collect()
}

fn size_hint(label: &str) -> f32 {
    // Parameter count from names like "qwen2.5-7b-instruct" or "llama-3.1-70b"; 0 when unknown.
    let lower = label.to_lowercase();
    let bytes = lower.as_bytes();
    let mut best = 0.0f32;
    for (index, _) in lower.match_indices('b') {
        let mut start = index;
        while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.') {
            start -= 1;
        }
        let after_ok = index + 1 >= bytes.len() || !bytes[index + 1].is_ascii_alphabetic();
        if start < index
            && after_ok
            && let Ok(value) = lower[start..index].parse::<f32>()
        {
            best = best.max(value);
        }
    }
    best
}

/// Rule-based choice: hard needs first (vision, a long context), then fit (code models for code,
/// reasoning models for hard questions), then cost (small and local for simple messages, larger for
/// hard ones).
pub fn by_rules(candidates: &[Candidate], task: &Task, prefer_local: bool) -> Option<Choice> {
    let mut best: Option<(f32, &Candidate, Vec<&str>)> = None;
    for candidate in candidates {
        let caps = &candidate.capabilities;
        if task.images > 0 && !caps.vision {
            continue;
        }
        if caps.context > 0 && task.tokens + 1024 > caps.context {
            continue;
        }
        let name = candidate.label.to_lowercase() + " " + &candidate.reference.to_lowercase();
        let size = size_hint(&name);
        let mut score = 0.0f32;
        let mut why = Vec::new();
        if task.images > 0 {
            why.push("it can see images");
        }
        if task.code
            && (name.contains("coder")
                || name.contains("code")
                || name.contains("devstral")
                || name.contains("codestral"))
        {
            score += 4.0;
            why.push("it is tuned for code");
        }
        if task.reasoning && caps.reasoning {
            score += 3.0;
            why.push("it reasons step by step");
        }
        if task.long && caps.long_context {
            score += 3.0;
            why.push("it has a long context");
        }
        let hard = task.code || task.reasoning || task.long;
        if task.simple {
            // Quick answers: the smallest capable model, local first.
            score += if candidate.local { 2.0 } else { 0.0 };
            score -= if size > 0.0 { size.ln() } else { 1.0 };
            why.push("the message is short and simple");
        } else if hard {
            score += if size > 0.0 {
                size.ln()
            } else if candidate.local {
                1.0
            } else {
                2.5
            };
        } else {
            score += if size > 0.0 { size.ln() * 0.5 } else { 1.0 };
        }
        if prefer_local && candidate.local {
            score += 1.0;
        }
        if best.as_ref().is_none_or(|(s, _, _)| score > *s) {
            best = Some((score, candidate, why));
        }
    }
    best.map(|(_, candidate, why)| Choice {
        reference: candidate.reference.clone(),
        reason: if why.is_empty() {
            format!("{} fits this message best", candidate.label)
        } else {
            format!("{}: {}", candidate.label, why.join(", "))
        },
        by: "rules",
    })
}

#[derive(Deserialize)]
struct Verdict {
    pick: usize,
    #[serde(default)]
    why: String,
}

fn router_prompt(candidates: &[Candidate], config: &RouterConfig, prompt: &str, task: &Task) -> String {
    let mut text = String::from(
        "You route a user's message to the best model for it. Weigh quality against cost and speed: simple messages go to small or local models, hard reasoning, code and long documents to stronger ones. A model that cannot see images cannot take a message with images.\nModels:\n",
    );
    for (index, candidate) in candidates.iter().enumerate() {
        let caps = &candidate.capabilities;
        let mut traits = vec![if candidate.local { "runs locally, free" } else { "API, paid" }];
        if caps.vision {
            traits.push("sees images");
        }
        if caps.reasoning {
            traits.push("reasoning");
        }
        if caps.tool_calling {
            traits.push("tools");
        }
        let note = config
            .notes
            .get(&candidate.reference)
            .map(|n| format!("; the user says: {}", n.trim()))
            .unwrap_or_default();
        text.push_str(&format!(
            "{}. {} ({}, context {}){note}\n",
            index + 1,
            candidate.label,
            traits.join(", "),
            caps.context
        ));
    }
    let mut excerpt: String = prompt.chars().take(MAX_PROMPT_CHARS).collect();
    if prompt.chars().count() > MAX_PROMPT_CHARS {
        excerpt.push_str(" […]");
    }
    text.push_str(&format!("\nThe message ({} tokens, {} images):\n<message>\n{}\n</message>\n\nAnswer with JSON only: {{\"pick\": <number>, \"why\": \"<under 12 words>\"}}", task.tokens, task.images, excerpt.replace("</message>", "")));
    text
}

fn parse_verdict(reply: &str, count: usize) -> Option<Verdict> {
    let reply = crate::tools::agent::take_thinking(reply).1;
    let start = reply.find('{')?;
    let end = reply[start..].find('}')? + start;
    let verdict: Verdict = serde_json::from_str(&reply[start..=end]).ok()?;
    (1..=count).contains(&verdict.pick).then_some(verdict)
}

fn quiet(backend: Backend) -> Backend {
    match backend {
        Backend::Local { path, mut settings } => {
            settings.max_tokens = 80;
            settings.think = Some(false);
            settings.sampling.temperature = 0.0;
            Backend::Local { path, settings }
        }
        Backend::Provider { id, model, .. } => Backend::Provider {
            id,
            model,
            options: crate::api::AskOptions { max_tokens: Some(120), temperature: Some(0.0), ..Default::default() },
        },
    }
}

/// Chooses the model for one message. The router model decides when one is set and answers in
/// time; the rules decide otherwise. Fails only when no model can take the message at all.
pub async fn choose(workspace: &Path, prompt: &str, images: usize, mode: &str) -> Result<Choice> {
    let config = crate::config::load(workspace)?;
    let router = config.router.clone();
    let task = analyze(prompt, images, mode);
    let mut pool = candidates(workspace, &router);
    pool.retain(|c| task.images == 0 || c.capabilities.vision);
    if pool.is_empty() {
        pool = candidates(workspace, &router);
    }
    anyhow::ensure!(!pool.is_empty(), "no model is available for Auto; download a model or connect a provider first");
    if pool.len() == 1 {
        return Ok(Choice {
            reference: pool[0].reference.clone(),
            reason: format!("{} is the only model Auto may use", pool[0].label),
            by: "rules",
        });
    }
    if !router.model.trim().is_empty()
        && let Ok((backend, _)) = super::adapter::resolve(workspace, &router.model, false, crate::config::Effort::Low)
    {
        let question = router_prompt(&pool, &router, prompt, &task);
        let asked = async {
            let mut turn = Turn::with_backend(workspace, quiet(backend), false, "", Vec::new(), &question).ok()?;
            match turn.advance().await.ok()? {
                Step::Reply(reply) => parse_verdict(&reply, pool.len()),
                _ => None,
            }
        };
        if let Ok(Some(verdict)) = tokio::time::timeout(ROUTER_TIMEOUT, asked).await {
            let picked = &pool[verdict.pick - 1];
            let why = verdict.why.trim();
            return Ok(Choice {
                reference: picked.reference.clone(),
                reason: if why.is_empty() {
                    format!("the router picked {}", picked.label)
                } else {
                    format!("{}: {why}", picked.label)
                },
                by: "router",
            });
        }
    }
    by_rules(&pool, &task, config.prefer_local).ok_or_else(|| anyhow::anyhow!("no model can take this message"))
}

/// A concrete model for work that happens outside a message (measuring the context, compacting):
/// what the rules would pick for an ordinary message.
pub fn standing(workspace: &Path) -> Option<String> {
    let config = crate::config::load(workspace).ok()?;
    let pool = candidates(workspace, &config.router);
    by_rules(&pool, &Task::default(), config.prefer_local).map(|c| c.reference)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::capability::Capabilities;

    fn model(reference: &str, local: bool, vision: bool, reasoning: bool) -> Candidate {
        let capabilities = Capabilities { text: true, vision, reasoning, context: 32_768, ..Default::default() };
        Candidate {
            reference: reference.into(),
            label: reference.rsplit(':').next().unwrap().into(),
            local,
            capabilities,
        }
    }

    #[test]
    fn rules_match_the_message() {
        let pool = vec![
            model("local:qwen2.5-1.5b-instruct", true, false, false),
            model("local:qwen2.5-coder-14b", true, false, false),
            model("provider:openai:gpt-4o", false, true, false),
            model("provider:deepseek:deepseek-r1", false, false, true),
        ];
        let pick =
            |prompt: &str, images, mode| by_rules(&pool, &analyze(prompt, images, mode), true).unwrap().reference;
        assert_eq!(pick("hi, thanks!", 0, "chat"), "local:qwen2.5-1.5b-instruct");
        assert_eq!(pick("refactor this python function and add a unit test", 0, "chat"), "local:qwen2.5-coder-14b");
        assert_eq!(pick("what is in this picture?", 1, "chat"), "provider:openai:gpt-4o");
        assert_eq!(
            pick("prove that the sum of two even numbers is even, step by step", 0, "chat"),
            "provider:deepseek:deepseek-r1"
        );
    }

    #[test]
    fn router_replies_are_checked() {
        assert_eq!(parse_verdict("<think>hmm</think>{\"pick\": 2, \"why\": \"code\"}", 3).map(|v| v.pick), Some(2));
        assert!(parse_verdict("{\"pick\": 7}", 3).is_none());
        assert!(parse_verdict("model two", 3).is_none());
        assert_eq!(size_hint("llama-3.1-70b-instruct"), 70.0);
        assert_eq!(size_hint("qwen2.5-1.5b"), 1.5);
        assert_eq!(size_hint("phi-mini"), 0.0);
    }

    #[test]
    fn native_voice_models_are_recognized() {
        use crate::model::capability::speaks_natively;
        assert!(speaks_natively("gpt-4o-audio-preview"));
        assert!(speaks_natively("openai/gpt-4o-mini-audio-preview"));
        assert!(speaks_natively("gpt-audio"));
        assert!(speaks_natively("qwen/qwen3-omni-flash"));
        assert!(!speaks_natively("gpt-4o"));
        assert!(!speaks_natively("whisper-1"));
    }
}
