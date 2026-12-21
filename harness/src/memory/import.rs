//! Importing memories and conversations from ChatGPT and Gemini exports and from Notion and Obsidian notes,
//! refusing archives that do not look right.

use super::zip::Archive;
use crate::session::{self, Message};
use anyhow::{Context, Result, bail};
use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

const JSON_LIMIT: u64 = 512 << 20;
const TEXT_LIMIT: u64 = 16 << 20;
const MAX_CONVERSATIONS: usize = 10_000;
const MAX_MESSAGES: usize = 5_000;
const MAX_NOTES: usize = 4_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Source {
    ChatGPT,
    Claude,
    Gemini,
    Notion,
    Obsidian,
}

impl Source {
    pub fn parse(value: &str) -> Result<Self> {
        Ok(match value.to_ascii_lowercase().as_str() {
            "chatgpt" => Self::ChatGPT,
            "claude" => Self::Claude,
            "gemini" => Self::Gemini,
            "notion" => Self::Notion,
            "obsidian" => Self::Obsidian,
            other => bail!("unsupported import source: {other}"),
        })
    }

    fn label(self) -> &'static str {
        match self {
            Self::ChatGPT => "ChatGPT",
            Self::Claude => "Claude",
            Self::Gemini => "Gemini",
            Self::Notion => "Notion",
            Self::Obsidian => "Obsidian",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub conversations: usize,
    pub messages: usize,
    pub memories: usize,
    pub skipped: usize,
    pub warnings: Vec<String>,
}

enum Input {
    Archive(Archive),
    File(Vec<u8>, String),
}

fn open(path: &Path) -> Result<Input> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        return Ok(Input::Archive(Archive::open(path)?));
    }
    let meta = std::fs::metadata(path).with_context(|| format!("cannot read {}", path.display()))?;
    let limit = if lower.ends_with(".json") { JSON_LIMIT } else { TEXT_LIMIT };
    if meta.len() > limit {
        bail!("{name} is larger than the {} MiB import limit", limit >> 20);
    }
    Ok(Input::File(std::fs::read(path)?, name))
}

pub fn run(workspace: &Path, source: Source, path: &Path) -> Result<Report> {
    let mut report = Report::default();
    match (source, open(path)?) {
        (Source::ChatGPT | Source::Claude | Source::Gemini, Input::File(bytes, name))
            if name.to_ascii_lowercase().ends_with(".json") =>
        {
            conversations_from_json(workspace, source, &bytes, &mut report)?;
        }
        (Source::ChatGPT | Source::Claude, Input::Archive(mut archive)) => {
            let entry = archive
                .entries
                .iter()
                .find(|e| e.name.rsplit('/').next() == Some("conversations.json"))
                .cloned()
                .context("the archive has no conversations.json; choose the export zip from the data export email")?;
            let bytes = archive.read(&entry, JSON_LIMIT)?;
            conversations_from_json(workspace, source, &bytes, &mut report)?;
        }
        (Source::Gemini, Input::Archive(mut archive)) => {
            let entry = archive
                .entries
                .iter()
                .find(|e| e.name.to_ascii_lowercase().contains("gemini") && e.name.to_ascii_lowercase().ends_with("myactivity.json"))
                .cloned()
                .context("the Takeout archive has no Gemini Apps MyActivity.json; export My Activity for Gemini Apps in JSON format")?;
            let bytes = archive.read(&entry, JSON_LIMIT)?;
            conversations_from_json(workspace, source, &bytes, &mut report)?;
        }
        (_, Input::Archive(mut archive)) => {
            let entries: Vec<_> = archive.entries.iter().filter(|e| is_note(&e.name)).cloned().collect();
            if entries.is_empty() {
                bail!("the archive has no Markdown or text notes");
            }
            for entry in entries.into_iter().take(MAX_NOTES) {
                match archive.read(&entry, TEXT_LIMIT) {
                    Ok(bytes) => note(workspace, source, &entry.name, &bytes, &mut report),
                    Err(error) => {
                        report.skipped += 1;
                        push_warning(&mut report, format!("{error:#}"));
                    }
                }
            }
        }
        (_, Input::File(bytes, name)) => {
            if !is_note(&name) {
                bail!("{name} is not a zip archive, JSON export, Markdown or text file");
            }
            note(workspace, source, &name, &bytes, &mut report);
        }
    }
    Ok(report)
}

fn is_note(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    (lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".txt"))
        && !lower.split('/').any(|part| part.starts_with('.'))
}

fn push_warning(report: &mut Report, warning: String) {
    if report.warnings.len() < 20 {
        report.warnings.push(warning);
    }
}

fn note(workspace: &Path, source: Source, name: &str, bytes: &[u8], report: &mut Report) {
    let Ok(text) = std::str::from_utf8(bytes) else {
        report.skipped += 1;
        return;
    };
    let body = strip_front_matter(text).trim();
    if body.is_empty() {
        report.skipped += 1;
        return;
    }
    let stem = name.rsplit('/').next().unwrap_or(name);
    let stem = stem.rsplit_once('.').map(|(s, _)| s).unwrap_or(stem);
    let title = notion_title(stem);
    let mut clipped: String = body.chars().take(super::MAX_TEXT_BYTES / 2).collect();
    while clipped.len() > super::MAX_TEXT_BYTES - 4 {
        clipped.pop();
    }
    if clipped.len() < body.len() {
        clipped.push('…');
    }
    match super::add(workspace, Some(&title), &clipped, source.label(), None) {
        Ok(_) => report.memories += 1,
        Err(error) => {
            report.skipped += 1;
            push_warning(report, format!("{title}: {error:#}"));
        }
    }
}

fn strip_front_matter(text: &str) -> &str {
    if let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n"))
        && let Some(end) = rest.find("\n---")
    {
        return rest[end + 4..].trim_start_matches(['\r', '\n']);
    }
    text
}

fn notion_title(stem: &str) -> String {
    let trimmed = match stem.rsplit_once(' ') {
        Some((head, tail)) if tail.len() == 32 && tail.bytes().all(|b| b.is_ascii_hexdigit()) => head,
        _ => stem,
    };
    trimmed.chars().take(super::MAX_TITLE_CHARS).collect()
}

fn conversations_from_json(workspace: &Path, source: Source, bytes: &[u8], report: &mut Report) -> Result<()> {
    let value: Value = serde_json::from_slice(bytes).context("the export is not valid JSON")?;
    let list = value.as_array().context("the export does not contain a list of conversations")?;
    let parsed: Vec<(String, Vec<Message>)> = match source {
        Source::ChatGPT => list.iter().take(MAX_CONVERSATIONS).filter_map(chatgpt).collect(),
        Source::Claude => list.iter().take(MAX_CONVERSATIONS).filter_map(claude).collect(),
        Source::Gemini => gemini(list),
        _ => Vec::new(),
    };
    if source != Source::Gemini {
        report.skipped += list.len().min(MAX_CONVERSATIONS).saturating_sub(parsed.len());
    }
    for (title, messages) in parsed {
        if messages.is_empty() {
            report.skipped += 1;
            continue;
        }
        let mut chat = session::new(
            if title.trim().is_empty() {
                format!("{} conversation", source.label())
            } else {
                title.chars().take(session::MAX_TITLE_CHARS).collect()
            },
            None,
            "chat",
        );
        chat.updated_at = messages.last().map(|m| m.timestamp).unwrap_or_else(Utc::now);
        report.messages += messages.len();
        chat.messages = messages;
        session::save(workspace, &chat)?;
        report.conversations += 1;
    }
    Ok(())
}

fn seconds(value: Option<&Value>) -> DateTime<Utc> {
    value.and_then(Value::as_f64).and_then(|s| Utc.timestamp_opt(s as i64, 0).single()).unwrap_or_else(Utc::now)
}

fn rfc3339(value: Option<&Value>) -> DateTime<Utc> {
    value
        .and_then(Value::as_str)
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(Utc::now)
}

fn message(role: &str, text: String, at: DateTime<Utc>) -> Message {
    let mut m = Message::new(role, text);
    m.timestamp = at;
    m
}

fn chatgpt(conversation: &Value) -> Option<(String, Vec<Message>)> {
    let title = conversation.get("title").and_then(Value::as_str).unwrap_or("").to_string();
    let mapping = conversation.get("mapping")?.as_object()?;
    let mut node = conversation.get("current_node").and_then(Value::as_str).map(str::to_string).or_else(|| {
        mapping
            .iter()
            .find(|(_, n)| n.get("children").and_then(Value::as_array).is_some_and(|c| c.is_empty()))
            .map(|(k, _)| k.clone())
    })?;
    let mut chain = Vec::new();
    let mut guard = 0;
    while let Some(entry) = mapping.get(&node) {
        guard += 1;
        if guard > MAX_MESSAGES * 4 {
            break;
        }
        if let Some(m) = entry.get("message") {
            let role = m.pointer("/author/role").and_then(Value::as_str).unwrap_or("");
            let parts: Vec<&str> = m
                .pointer("/content/parts")
                .and_then(Value::as_array)
                .map(|p| p.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let text = parts.join("\n").trim().to_string();
            let hidden =
                m.pointer("/metadata/is_visually_hidden_from_conversation").and_then(Value::as_bool).unwrap_or(false);
            if (role == "user" || role == "assistant") && !text.is_empty() && !hidden {
                chain.push(message(role, text, seconds(m.get("create_time"))));
            }
        }
        match entry.get("parent").and_then(Value::as_str) {
            Some(parent) => node = parent.to_string(),
            None => break,
        }
    }
    chain.reverse();
    chain.truncate(MAX_MESSAGES);
    Some((title, chain))
}

fn claude(conversation: &Value) -> Option<(String, Vec<Message>)> {
    let title = conversation.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let messages = conversation.get("chat_messages")?.as_array()?;
    let out = messages
        .iter()
        .take(MAX_MESSAGES)
        .filter_map(|m| {
            let role = match m.get("sender").and_then(Value::as_str)? {
                "human" => "user",
                "assistant" => "assistant",
                _ => return None,
            };
            let text =
                m.get("text").and_then(Value::as_str).map(str::to_string).filter(|t| !t.trim().is_empty()).or_else(
                    || {
                        m.get("content").and_then(Value::as_array).map(|parts| {
                            parts
                                .iter()
                                .filter_map(|p| p.get("text").and_then(Value::as_str))
                                .collect::<Vec<_>>()
                                .join("\n")
                        })
                    },
                )?;
            let text = text.trim().to_string();
            (!text.is_empty()).then(|| message(role, text, rfc3339(m.get("created_at"))))
        })
        .collect();
    Some((title, out))
}

fn strip_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' => {
                inside = false;
                out.push(' ');
            }
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    let replaced = out
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    replaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn gemini(list: &[Value]) -> Vec<(String, Vec<Message>)> {
    let mut days: BTreeMap<String, Vec<Message>> = BTreeMap::new();
    for item in list.iter().take(MAX_CONVERSATIONS * 10) {
        let Some(title) = item.get("title").and_then(Value::as_str) else { continue };
        let Some(prompt) = title.strip_prefix("Prompted ").map(str::trim).filter(|p| !p.is_empty()) else { continue };
        let at = rfc3339(item.get("time"));
        let day = at.format("%Y-%m-%d").to_string();
        let answer = item
            .get("safeHtmlItem")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|i| i.get("html").and_then(Value::as_str))
                    .map(strip_html)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        let entry = days.entry(day).or_default();
        if entry.len() + 2 > MAX_MESSAGES {
            continue;
        }
        entry.push(message("user", prompt.to_string(), at));
        if !answer.trim().is_empty() {
            entry.push(message("assistant", answer, at));
        }
    }
    days.into_iter()
        .map(|(day, mut messages)| {
            messages.sort_by_key(|m| m.timestamp);
            (format!("Gemini, {day}"), messages)
        })
        .collect()
}
