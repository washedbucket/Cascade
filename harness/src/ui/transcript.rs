//! The conversation: your message in a barred block, answers indented under it, reasoning and
//! tool calls as rows of their own, a shell command with its output, and a line under each answer naming the model.

use super::thought;
use crate::session::Message;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

const CALL: &str = "<tool name=\"";
const CALL_END: &str = "</tool>";
const RESULT: &str = "<tool_result";
const RESULT_END: &str = "</tool_result>";
/// Lines of a command's output shown before it is opened.
const OUTPUT_LINES: usize = 10;
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Blank,
    User,
    Text,
    /// The "Thought" line over the reasoning.
    Header,
    Reasoning,
    Tool,
    Output,
    Failed,
    Working,
    Footer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub kind: Kind,
    pub text: String,
}

fn row(kind: Kind, text: impl Into<String>) -> Row {
    Row { kind, text: text.into() }
}

pub fn spinner(millis: u128) -> &'static str {
    SPINNER[(millis / 80) as usize % SPINNER.len()]
}

/// What a finished reply ran and how long it took.
#[derive(Debug, Default)]
struct Kept {
    rows: Vec<Row>,
    secs: u64,
}

#[derive(Debug, Default)]
pub struct Memory {
    /// Current limit: tool rows and turn times live for this run only; store them in the message when reopened chats need them.
    kept: HashMap<u64, Kept>,
    /// Reasoning and long command output opened (Ctrl-T or a click).
    pub show: bool,
}

fn key(reply: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    reply.hash(&mut hash);
    hash.finish()
}

impl Memory {
    pub fn keep(&mut self, reply: &str, rows: Vec<Row>, secs: u64) {
        self.kept.insert(key(reply), Kept { rows, secs });
    }
}

/// The turn that is running or waiting for approval.
pub struct Live {
    /// The streamed text, with the results of its tool calls.
    pub raw: String,
    pub running: bool,
    pub thinking: bool,
    pub thought_secs: u64,
    pub millis: u128,
}

/// Only the result blocks of what goes back to the model.
pub fn result_blocks(mut text: &str) -> String {
    let mut out = String::new();
    while let Some(start) = text.find(RESULT) {
        let end = text[start..].find(RESULT_END).map_or(text.len(), |end| start + end + RESULT_END.len());
        out.push('\n');
        out.push_str(&text[start..end]);
        text = &text[end..];
    }
    out
}

enum Item {
    Words(String),
    Call { name: String, args: serde_json::Value, result: Option<(String, String)> },
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    tag.split_once(&format!("{name}=\""))?.1.split('"').next()
}

fn items(mut left: &str) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    loop {
        let (call, result) = (left.find(CALL), left.find(RESULT));
        let Some(start) = [call, result].into_iter().flatten().min() else { break };
        out.push(Item::Words(left[..start].to_string()));
        let is_call = call == Some(start);
        let end_tag = if is_call { CALL_END } else { RESULT_END };
        let block = &left[start..];
        let close = block.find(end_tag);
        let inside = &block[..close.unwrap_or(block.len())];
        let (tag, body) = inside.split_once('>').unwrap_or((inside, ""));
        if is_call {
            let name = attribute(tag, "name").unwrap_or_default().to_string();
            out.push(Item::Call { name, args: serde_json::from_str(body.trim()).unwrap_or_default(), result: None });
        } else {
            let found = (attribute(tag, "status").unwrap_or("ok").to_string(), body.trim().to_string());
            let wanted = attribute(tag, "name");
            // The oldest call still without a result; failing that, the oldest one a "still running" note answered.
            let waits = |item: &Item, running: bool| {
                matches!(item, Item::Call { name, result, .. }
                if wanted == Some(name.as_str()) && result.as_ref().map(|r| r.0 == "running") == running.then_some(true))
            };
            let at = out.iter().position(|i| waits(i, false)).or_else(|| out.iter().position(|i| waits(i, true)));
            if let Some(Item::Call { result, .. }) = at.map(|at| &mut out[at]) {
                *result = Some(found);
            }
        }
        left = close.map_or("", |close| &block[close + end_tag.len()..]);
    }
    out.push(Item::Words(left.to_string()));
    out
}

fn argument(args: &serde_json::Value) -> String {
    if let Some(argv) = args.get("argv").and_then(|v| v.as_array()) {
        return argv.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(" ");
    }
    ["path", "pattern", "query", "url", "task", "command", "name", "message", "image"]
        .iter()
        .find_map(|key| args.get(key).and_then(|v| v.as_str()))
        .unwrap_or_default()
        .to_string()
}

/// `lines` as command output, cut to the first few unless opened.
fn output<'a>(lines: impl Iterator<Item = &'a str>, show: bool, out: &mut Vec<Row>) {
    let lines: Vec<&str> = lines.collect();
    let shown = if show { lines.len() } else { lines.len().min(OUTPUT_LINES) };
    out.extend(lines[..shown].iter().map(|line| row(Kind::Output, *line)));
    if shown < lines.len() {
        out.push(row(Kind::Output, format!("… {} more lines · click to expand", lines.len() - shown)));
    }
}

fn call_rows(
    name: &str,
    args: &serde_json::Value,
    result: Option<&(String, String)>,
    millis: Option<u128>,
    out: &mut Vec<Row>,
) {
    let arg = argument(args);
    let spin = millis.filter(|_| result.is_none()).map(spinner);
    let failed = result.is_some_and(|(status, _)| status == "error");
    if matches!(name, "command_run" | "sandbox_run" | "remote_run") {
        out.push(row(if failed { Kind::Failed } else { Kind::Tool }, format!("{} {arg}", spin.unwrap_or("$"))));
        if let Some((_, body)) = result {
            // The whole output is kept; drawing cuts it.
            out.extend(body.lines().map(|line| row(Kind::Output, line)));
        }
        return;
    }
    let (icon, title) = match name {
        "file_read" => ("→", "Read"),
        "file_list" => ("→", "List"),
        "file_glob" => ("✱", "Glob"),
        "file_write" => ("←", "Write"),
        "file_edit" => ("←", "Edit"),
        "web_fetch" => ("%", "WebFetch"),
        "web_search" => ("◈", "WebSearch"),
        "task_list" => ("⚙", "Todos"),
        "delegate" => ("│", "Task"),
        other => ("⚙", other),
    };
    out.push(row(
        if failed { Kind::Failed } else { Kind::Tool },
        format!("{} {title} {arg}", spin.unwrap_or(icon)).trim_end().to_string(),
    ));
    if let Some(tasks) = args.get("items").and_then(|v| v.as_array()) {
        out.extend(tasks.iter().map(|task| {
            let mark = match task["status"].as_str() {
                Some("done") => "✓",
                Some("active") => "•",
                _ => " ",
            };
            row(Kind::Output, format!("[{mark}] {}", task["text"].as_str().unwrap_or_default()))
        }));
    }
    if let Some((_, body)) = result.filter(|_| failed) {
        out.push(row(Kind::Failed, format!("  {}", body.lines().next().unwrap_or_default())));
    }
}

fn words(text: &str, out: &mut Vec<Row>) {
    if !text.trim().is_empty() {
        out.extend(text.trim().lines().map(|line| row(Kind::Text, line)));
    }
}

/// Splits streamed text into the rows up to its last tool call and the words written after it. `millis` set means the
/// turn is running, so a call with no result yet spins.
pub fn trace(raw: &str, millis: Option<u128>) -> (Vec<Row>, String) {
    let mut found = items(raw);
    let tail = match found.pop() {
        Some(Item::Words(tail)) => tail,
        _ => String::new(),
    };
    let mut rows = Vec::new();
    for item in &found {
        match item {
            Item::Words(text) => words(text, &mut rows),
            Item::Call { name, args, result } => call_rows(name, args, result.as_ref(), millis, &mut rows),
        }
    }
    (rows, tail.trim().to_string())
}

/// Adds tool rows, cutting each run of output lines.
fn tool_rows(rows: &[Row], show: bool, out: &mut Vec<Row>) {
    for run in rows.chunk_by(|a, b| a.kind == Kind::Output && b.kind == Kind::Output) {
        if run[0].kind == Kind::Output {
            output(run.iter().map(|r| r.text.as_str()), show, out);
        } else {
            out.extend_from_slice(run);
        }
    }
}

fn thought_rows(thought: &str, secs: Option<u64>, show: bool, out: &mut Vec<Row>) {
    let time = secs.map_or_else(String::new, |s| format!(" · {s}s"));
    out.push(row(Kind::Header, format!("{} Thought{time}", if show { "-" } else { "+" })));
    if show {
        out.extend(thought.lines().map(|line| row(Kind::Reasoning, line)));
    }
}

fn message_rows(message: &Message, memory: &Memory) -> Vec<Row> {
    let mut out = Vec::new();
    if message.role != "assistant" && message.role != "cascade" {
        out.push(row(Kind::User, ""));
        out.extend(message.content.lines().map(|line| row(Kind::User, line)));
        out.push(row(Kind::User, ""));
    } else if message.content.starts_with("$ cascade ") {
        let mut lines = message.content.lines();
        out.extend(lines.next().map(|command| row(Kind::Tool, command)));
        output(lines, memory.show, &mut out);
    } else {
        let kept = memory.kept.get(&key(&message.content));
        let (thought, rest) = thought::split(&message.content);
        if !thought.is_empty() {
            thought_rows(&thought, message.thought_seconds.map(|s| s as u64), memory.show, &mut out);
        }
        if let Some(kept) = kept {
            tool_rows(&kept.rows, memory.show, &mut out);
        }
        words(&rest, &mut out);
        if let Some(model) = &message.model {
            let time = kept.map_or_else(String::new, |k| format!(" · {}s", k.secs));
            out.push(row(Kind::Footer, format!("{model}{time}")));
        }
    }
    out.push(row(Kind::Blank, ""));
    out
}

fn live_rows(live: &Live, show: bool) -> Vec<Row> {
    let mut out = Vec::new();
    let (thought, rest) = thought::split(&live.raw);
    if !thought.is_empty() && !live.thinking {
        thought_rows(&thought, Some(live.thought_secs), show, &mut out);
    }
    let (rows, tail) = trace(&rest, live.running.then_some(live.millis));
    tool_rows(&rows, show, &mut out);
    words(&tail, &mut out);
    if live.running && (live.thinking || out.is_empty()) {
        let time = if live.thinking { format!(" · {}s", live.thought_secs) } else { String::new() };
        out.push(row(Kind::Working, format!("{} Thinking{time}", spinner(live.millis))));
        if show {
            out.extend(thought.lines().map(|line| row(Kind::Reasoning, line)));
        }
    }
    out
}

fn wrap(line: &str, width: usize) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    chars.chunks(width).map(|c| c.iter().collect()).collect()
}

/// The newest rows of the conversation that fit, wrapped to `width` less the three columns of the bar or indent.
pub fn tail(
    messages: &[Message],
    live: Option<&Live>,
    memory: &Memory,
    width: usize,
    height: usize,
    scroll: usize,
) -> Vec<Row> {
    let width = width.saturating_sub(3).max(1);
    let height = height.max(1);
    let wrapped = |rows: Vec<Row>| -> Vec<Row> {
        rows.iter().flat_map(|r| wrap(&r.text, width).into_iter().map(|text| row(r.kind, text))).collect()
    };
    let mut blocks: Vec<Vec<Row>> = Vec::new();
    let mut used = 0;
    if let Some(live) = live {
        blocks.push(wrapped(live_rows(live, memory.show)));
        used += blocks[0].len();
    }
    for message in messages.iter().rev() {
        if used >= height + scroll {
            break;
        }
        let rows = wrapped(message_rows(message, memory));
        used += rows.len();
        blocks.push(rows);
    }
    let mut out: Vec<Row> = blocks.into_iter().rev().flatten().collect();
    while out.last().is_some_and(|r| r.kind == Kind::Blank) {
        out.pop();
    }
    out.truncate(out.len() - scroll.min(out.len().saturating_sub(height)));
    out.drain(..out.len().saturating_sub(height));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_keeps_newest_rows_visible() {
        let messages: Vec<_> = (0..50)
            .map(|i| Message::new(if i % 2 == 0 { "user" } else { "assistant" }, format!("message {i}")))
            .collect();
        let rows = tail(&messages, None, &Memory::default(), 40, 5, 0);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows.last(), Some(&row(Kind::Text, "message 49")));
    }

    #[test]
    fn tail_wraps_long_lines_and_shows_the_running_turn() {
        let live = Live { raw: String::new(), running: true, thinking: false, thought_secs: 0, millis: 0 };
        let rows = tail(&[Message::new("user", "x".repeat(25))], Some(&live), &Memory::default(), 13, 10, 0);
        let texts: Vec<_> = rows.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["", "xxxxxxxxxx", "xxxxxxxxxx", "xxxxx", "", "", "⠋ Thinking"]);
    }
}
