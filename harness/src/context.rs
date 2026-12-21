//! Fitting a conversation into a model's window: recent turns kept whole, older ones split into passages and recalled
//! by relevance, summaries kept first, all within a token budget.

use crate::security::guard::{self, Trust};
use crate::session::Message;
use serde::Serialize;

const CHUNK_CHARS: usize = 1600;
const CHARS_PER_TOKEN: usize = 4;
const RECENT_SHARE: f64 = 0.65;
const MIN_RECENT: usize = 2;

#[derive(Debug, Clone)]
pub struct Source {
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub budget_tokens: usize,
    pub used_tokens: usize,
    pub kept_messages: usize,
    pub moved_messages: usize,
    pub stored_chunks: usize,
    pub recalled_chunks: usize,
    pub stored_tokens: usize,
    pub estimated: bool,
    pub native: bool,
}

#[derive(Debug, Clone)]
pub struct Packed {
    pub messages: Vec<Message>,
    pub recalled: Option<String>,
    pub report: Report,
}

pub fn tokens(text: &str) -> usize {
    text.chars().count().div_ceil(CHARS_PER_TOKEN)
}

struct Chunk {
    label: String,
    order: usize,
    text: String,
}

fn chunks(label: &str, order: usize, text: &str, out: &mut Vec<Chunk>) {
    let mut current = String::new();
    for piece in text.split_inclusive('\n') {
        if current.chars().count() + piece.chars().count() > CHUNK_CHARS && !current.trim().is_empty() {
            out.push(Chunk { label: label.to_string(), order, text: std::mem::take(&mut current) });
        }
        if piece.chars().count() > CHUNK_CHARS {
            let chars: Vec<char> = piece.chars().collect();
            for part in chars.chunks(CHUNK_CHARS) {
                out.push(Chunk { label: label.to_string(), order, text: part.iter().collect() });
            }
        } else {
            current.push_str(piece);
        }
    }
    if !current.trim().is_empty() {
        out.push(Chunk { label: label.to_string(), order, text: current });
    }
}

pub fn pack(system: &str, history: &[Message], sources: &[Source], query: &str, budget_tokens: usize) -> Packed {
    let budget = budget_tokens.max(512);
    let fixed = tokens(system) + tokens(query) + 64;
    let summary_at = history.iter().rposition(|m| m.role == crate::session::SUMMARY_ROLE);
    let visible = crate::session::context_after_summary(history);
    let before_summary: Vec<&Message> = summary_at
        .map(|at| history[..at].iter().filter(|m| crate::session::is_shown(&m.role)).collect())
        .unwrap_or_default();
    let everything = fixed
        + visible.iter().map(|m| tokens(&m.content) + 4).sum::<usize>()
        + sources.iter().map(|s| tokens(&s.text) + 8).sum::<usize>();
    let stored_tokens = before_summary.iter().map(|m| tokens(&m.content)).sum::<usize>()
        + sources.iter().map(|s| tokens(&s.text)).sum::<usize>();
    if everything <= budget && before_summary.is_empty() {
        let recalled = (!sources.is_empty()).then(|| {
            let body: String = sources.iter().map(|s| format!("## {}\n{}\n", s.title, s.text)).collect();
            guard::wrap(&body, Trust::Document, "attached sources")
        });
        return Packed {
            messages: visible.clone(),
            recalled,
            report: Report {
                budget_tokens: budget,
                used_tokens: everything,
                kept_messages: visible.len(),
                stored_tokens,
                estimated: true,
                native: true,
                ..Default::default()
            },
        };
    }
    let recent_budget = ((budget.saturating_sub(fixed)) as f64 * RECENT_SHARE) as usize;
    let mut kept: Vec<Message> = Vec::new();
    let mut used = 0usize;
    let mut moved: Vec<(usize, &Message)> = Vec::new();
    let has_summary = summary_at.is_some();
    for (index, message) in visible.iter().enumerate().rev() {
        let cost = tokens(&message.content) + 4;
        let is_summary = has_summary && index == 0;
        if is_summary || kept.len() < MIN_RECENT || used + cost <= recent_budget {
            used += cost;
            kept.push(message.clone());
        } else {
            moved.push((index, message));
        }
    }
    kept.reverse();
    let mut pool: Vec<Chunk> = Vec::new();
    for (order, message) in before_summary.iter().enumerate() {
        chunks(&format!("earlier {} message", message.role), order, &message.content, &mut pool);
    }
    for (index, message) in &moved {
        chunks(&format!("earlier {} message", message.role), before_summary.len() + index, &message.content, &mut pool);
    }
    for source in sources {
        chunks(&source.title, usize::MAX, &source.text, &mut pool);
    }
    let stored_chunks = pool.len();
    let recent_words: String = kept.iter().rev().take(2).map(|m| m.content.as_str()).collect::<Vec<_>>().join(" ");
    let documents: Vec<Vec<String>> = pool.iter().map(|c| crate::memory::words(&c.text)).collect();
    let ranked = crate::memory::rank(&documents, &format!("{query} {query} {recent_words}"));
    let room = budget.saturating_sub(fixed + used + 64);
    let mut picked: Vec<usize> = Vec::new();
    let mut spent = 0usize;
    for (_, index) in ranked {
        let cost = tokens(&pool[index].text) + 12;
        if spent + cost > room {
            continue;
        }
        spent += cost;
        picked.push(index);
    }
    picked.sort_by_key(|i| (pool[*i].order, *i));
    let recalled = (!picked.is_empty()).then(|| {
        let body: String = picked
            .iter()
            .map(|i| format!("[{}]\n{}\n", pool[*i].label, pool[*i].text.trim()))
            .collect::<Vec<_>>()
            .join("\n");
        guard::wrap(&body, Trust::Document, "recalled context from earlier in this conversation and attached sources")
    });
    Packed {
        messages: kept.clone(),
        recalled,
        report: Report {
            budget_tokens: budget,
            used_tokens: fixed + used + spent,
            kept_messages: kept.len(),
            moved_messages: moved.len() + before_summary.len(),
            stored_chunks,
            recalled_chunks: picked.len(),
            stored_tokens: stored_tokens + moved.iter().map(|(_, m)| tokens(&m.content)).sum::<usize>(),
            estimated: true,
            native: false,
        },
    }
}

pub fn budget_for(
    capabilities: &crate::model::capability::Capabilities,
    configured: usize,
    reserve_output: usize,
) -> usize {
    let window = if configured > 0 { capabilities.context.min(configured.max(1024)) } else { capabilities.context };
    window.saturating_sub(reserve_output).max(512)
}
