//! Training data: samples read from JSONL (chat messages, prompt and completion, or text) or a plain text file,
//! with the teacher's next-token probabilities for logit distillation.

use crate::engine::chat::{self, Message, Template};
use crate::engine::tokenizer::Tokenizer;
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::path::Path;

const MAX_DATA_BYTES: u64 = 512 * 1024 * 1024;

pub struct Sample {
    pub ids: Vec<u32>,
    pub targets: Vec<Option<u32>>,
    /// The teacher's most likely next tokens and their probabilities at each position, for logit
    /// distillation; empty for plain training.
    pub soft: Vec<Vec<(u32, f32)>>,
}

pub struct Format<'a> {
    pub tokenizer: &'a Tokenizer,
    pub template: Option<Template>,
    pub end: Option<u32>,
}

impl Format<'_> {
    fn render(&self, chat: &[Message<'_>]) -> String {
        match self.template {
            Some(t) => chat::apply(t, chat, true),
            None => {
                let mut out = String::new();
                for m in chat {
                    out.push_str(&format!("{}: {}\n", m.role, m.content));
                }
                out.push_str("assistant: ");
                out
            }
        }
    }

    fn supervised(&self, chat: &[Message<'_>], reply: &str, max_len: usize) -> Option<Sample> {
        let prefix = self.tokenizer.encode(&self.render(chat), true);
        let mut answer = self.tokenizer.encode(reply, false);
        if let Some(end) = self.end {
            answer.push(end);
        }
        if answer.is_empty() {
            return None;
        }
        let mut ids = prefix.clone();
        ids.extend_from_slice(&answer);
        let start = prefix.len();
        let mut targets: Vec<Option<u32>> =
            (0..ids.len()).map(|t| (t + 1 >= start && t + 1 < ids.len()).then(|| ids[t + 1])).collect();
        if ids.len() > max_len + 1 {
            let cut = ids.len() - (max_len + 1);
            ids.drain(..cut);
            targets.drain(..cut);
        }
        ids.pop();
        targets.pop();
        targets.iter().any(Option::is_some).then_some(Sample { ids, targets, soft: Vec::new() })
    }

    fn plain(&self, text: &str, max_len: usize, out: &mut Vec<Sample>) {
        let ids = self.tokenizer.encode(text, true);
        let window = max_len.max(8) + 1;
        let mut start = 0;
        while start + 2 <= ids.len() {
            let end = (start + window).min(ids.len());
            let slice = &ids[start..end];
            out.push(Sample {
                ids: slice[..slice.len() - 1].to_vec(),
                targets: slice[1..].iter().map(|t| Some(*t)).collect(),
                soft: Vec::new(),
            });
            if end == ids.len() {
                break;
            }
            start = end - 1;
        }
    }
}

fn messages(value: &Value) -> Option<Vec<(String, String)>> {
    let items = value.get("messages").or_else(|| value.get("conversations"))?.as_array()?;
    items
        .iter()
        .map(|m| {
            let role = m.get("role").or_else(|| m.get("from"))?.as_str()?;
            let role = match role {
                "human" | "user" => "user",
                "gpt" | "assistant" | "model" => "assistant",
                "system" => "system",
                other => other,
            };
            let content = m.get("content").or_else(|| m.get("value"))?.as_str()?;
            Some((role.to_string(), content.to_string()))
        })
        .collect()
}

pub fn load(path: &Path, format: &Format<'_>, max_len: usize) -> Result<Vec<Sample>> {
    let meta = std::fs::metadata(path).with_context(|| format!("cannot read {}", path.display()))?;
    ensure!(
        meta.is_file() && meta.len() <= MAX_DATA_BYTES,
        "the dataset must be a file of at most {} MB",
        MAX_DATA_BYTES >> 20
    );
    let text = std::fs::read_to_string(path)?;
    let mut out = Vec::new();
    let jsonl = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("jsonl") || e.eq_ignore_ascii_case("json"));
    if !jsonl {
        format.plain(&text, max_len, &mut out);
        ensure!(!out.is_empty(), "the text file produced no training samples");
        return Ok(out);
    }
    for (number, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let value: Value =
            serde_json::from_str(line).with_context(|| format!("line {} is not valid JSON", number + 1))?;
        if let Some(turns) = messages(&value) {
            for (index, (role, content)) in turns.iter().enumerate() {
                if role != "assistant" {
                    continue;
                }
                let chat: Vec<Message<'_>> =
                    turns[..index].iter().map(|(r, c)| Message { role: r.as_str(), content: c.as_str() }).collect();
                if let Some(sample) = format.supervised(&chat, content, max_len) {
                    out.push(sample);
                }
            }
        } else if let (Some(prompt), Some(completion)) = (
            value.get("prompt").and_then(Value::as_str),
            value.get("completion").or_else(|| value.get("response")).and_then(Value::as_str),
        ) {
            let chat = [Message { role: "user", content: prompt }];
            if let Some(sample) = format.supervised(&chat, completion, max_len) {
                out.push(sample);
            }
        } else if let Some(text) = value.get("text").and_then(Value::as_str) {
            format.plain(text, max_len, &mut out);
        } else {
            bail!("line {} has none of messages, prompt and completion, or text", number + 1);
        }
    }
    ensure!(!out.is_empty(), "the dataset produced no training samples");
    Ok(out)
}
