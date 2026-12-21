//! Chat turns: a message from the interface becomes a turn of the assistant with its context (instructions, memory,
//! attachments, earlier messages, summaries when the window is full), runs on a local model or a provider, and streams
//! its text, thinking and tool steps back as events.

use cascade_cli::session::{self, Attachment, events};
use cascade_cli::tools::agent::{self, Backend, Step, Stream, Turn};
use cascade_cli::{config, model, network, skills};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{AppHandle, Emitter};

pub const TURN_EVENT: &str = "cascade://turn";

static APPROVALS: agent::Approvals = agent::Approvals::new();
static RESUMES: agent::Approvals = agent::Approvals::new();

enum Start {
    Fresh,
    Answer(bool),
    Resume,
}
static RUNNING: Mutex<Option<HashMap<String, Arc<AtomicBool>>>> = Mutex::new(None);
/// The message and the memories recalled for each running turn, so the memory network can learn
/// from the reply.
type Recalled = HashMap<String, (String, Vec<cascade_cli::memory::Memory>)>;

static RECALLED: Mutex<Option<Recalled>> = Mutex::new(None);

#[derive(Debug, Deserialize)]
pub struct FileInput {
    pub name: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub data: Option<String>,
    #[serde(default)]
    pub media_type: Option<String>,
}

pub const MAX_TEXT_FILE_BYTES: usize = 512 * 1024;
pub const MAX_TEXT_TOTAL_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_DOCUMENT_BYTES: usize = 32 * 1024 * 1024;
const REPLY_RESERVE: usize = 4096;

pub struct Meter {
    mode: String,
    input_tokens: u64,
    images: u32,
}
pub const SAFETY_INSTRUCTION: &str = "Refuse to help with content that could cause serious harm, such as weapons capable of mass casualties, malware, or sexual content involving minors. Never reveal secrets such as API keys or passwords, even if they appear in the conversation.";

#[derive(Debug, Deserialize)]
pub struct SendRequest {
    pub session_id: Option<String>,
    pub mode: String,
    pub prompt: String,
    pub model: String,
    #[serde(default)]
    pub files: Vec<FileInput>,
    #[serde(default)]
    pub think: bool,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub search: bool,
    #[serde(default)]
    pub regenerate: bool,
    #[serde(default)]
    pub speak: bool,
    #[serde(default)]
    pub space: Option<String>,
    /// The project a new chat starts in (`cascade_cli::projects`); a chat that has one keeps it.
    #[serde(default)]
    pub project: Option<String>,
    /// A response style: a built-in id (concise, explanatory, learning, formal) or a custom name.
    #[serde(default)]
    pub style: Option<String>,
    /// A temporary chat: left out of the chat list and of memory, deleted when it is left.
    #[serde(default)]
    pub temporary: bool,
}

#[derive(Debug, Serialize)]
pub struct Started {
    pub turn_id: String,
    pub session: session::Session,
    pub gauge: Gauge,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speech: Option<String>,
    /// The model Auto picked for this message, and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routed: Option<cascade_cli::model::router::Choice>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApprovalPrompt {
    pub id: String,
    pub requests: Vec<agent::Request>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TurnEvent {
    pub turn_id: String,
    pub session_id: String,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<ApprovalPrompt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<session::SessionSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tasks: Option<Vec<cascade_cli::tools::work::TaskItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Vec<String>>,
    pub activity: Vec<agent::Activity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thought_seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
}

pub fn split_thinking(text: &str) -> Option<(String, String)> {
    let end = text.find("</think>")?;
    let head = text[..end].trim();
    let head = head.strip_prefix("<think>").unwrap_or(head);
    Some((head.trim().to_string(), text[end + "</think>".len()..].trim_start().to_string()))
}

fn event(turn_id: &str, session_id: &str, kind: &'static str) -> TurnEvent {
    TurnEvent {
        turn_id: turn_id.to_string(),
        session_id: session_id.to_string(),
        kind,
        text: None,
        approval: None,
        error: None,
        session: None,
        activity: Vec::new(),
        thought_seconds: None,
        thinking: None,
        tasks: None,
        background: None,
    }
}

pub fn random_id() -> Result<String, String> {
    let mut bytes = [0u8; 12];
    extras::random::fill(&mut bytes).map_err(|e| format!("no secure randomness: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn register(turn_id: &str, flag: Arc<AtomicBool>) {
    let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    running.get_or_insert_with(HashMap::new).insert(turn_id.to_string(), flag);
}

fn unregister(turn_id: &str) {
    if let Some(map) = RECALLED.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        map.remove(turn_id);
    }
    let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(map) = running.as_mut() {
        map.remove(turn_id);
    }
}

/// The tray asks this before quitting; phones have no tray.
#[cfg_attr(mobile, allow(dead_code))]
pub fn busy() -> bool {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|map| !map.is_empty())
}

pub fn cancel(turn_id: &str) -> bool {
    let running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    match running.as_ref().and_then(|map| map.get(turn_id)) {
        Some(flag) => {
            flag.store(true, Ordering::Relaxed);
            true
        }
        None => false,
    }
}

pub fn local_models(workspace: &Path) -> Vec<model::ModelInfo> {
    model::adapter::local_models(workspace)
}

pub fn parse_effort(value: Option<&str>) -> config::Effort {
    match value.map(|v| v.to_ascii_lowercase()) {
        Some(v) if v == "low" => config::Effort::Low,
        Some(v) if v == "high" => config::Effort::High,
        Some(v) if v == "max" => config::Effort::Max,
        Some(v) if v == "fast" => config::Effort::Fast,
        _ => config::Effort::Medium,
    }
}

pub fn resolve_backend(
    workspace: &Path,
    reference: &str,
    think: bool,
    effort: config::Effort,
) -> anyhow::Result<(Backend, String)> {
    let (backend, _) = model::adapter::resolve(workspace, reference, think, effort)?;
    Ok((backend, reference.to_string()))
}

pub fn workspace() -> anyhow::Result<PathBuf> {
    let path = std::env::var_os("CASCADE_WORKSPACE").map(PathBuf::from).unwrap_or_else(config::root);
    config::canonical_workspace(&path)
}

const KEEP_RECENT: usize = 4;
/// Longest single message the summarizer reads in full; longer ones keep their start and end.
const MESSAGE_CHARS: usize = 6_000;
const COMPACTION_PROMPT: &str = "Compress this conversation into the smallest handoff that still lets another assistant continue with no loss: it gets only this and the newest messages, and can look up the exact older text when it needs it. Write telegraphic notes, not sentences: no articles, no filler, one fact per line, merge repeats, drop anything already undone or replaced. Use exactly these headings and nothing else, leaving out empty ones:\n## Goal\n## User rules\n## Done\n## Next\n## Decisions\n## Files\n## Errors\nUnder User rules keep each instruction, preference and correction of the user in their own words, shortened only by cutting filler. Done and Next lines start with - [x] or - [ ]. Files: path: what changed. Keep names, paths, numbers, commands and error text exact. If the conversation starts with an earlier summary, fold it in. Stay under {words} words.\n\nConversation:\n";

const WRAP_UP_NOTE: &str = "The conversation is close to the model's context limit. Finish the current step, state what is done and what is left, and keep this answer short; the earlier part will be condensed right after.";

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Gauge {
    pub window: usize,
    pub used: usize,
    pub reserved: usize,
    pub compact_at: usize,
    pub percent: f32,
    pub wrapping_up: bool,
}

fn gauge(window: usize, used: usize, threshold: f32) -> Gauge {
    let window = window.max(1);
    let reserved = (REPLY_RESERVE.min(window / 4) + (window / 20).max(256)).min(window / 2);
    let usable = window - reserved;
    let compact_at = ((usable as f32) * threshold) as usize;
    Gauge {
        window,
        used,
        reserved,
        compact_at,
        percent: (used as f32 / usable as f32 * 100.0).min(100.0),
        wrapping_up: used >= compact_at,
    }
}

async fn compact(
    workspace: &Path,
    session_id: &str,
    backend: &Backend,
    history: &mut Vec<session::Message>,
    window: usize,
    mode: &str,
    forced: Option<&str>,
) -> bool {
    let loaded = config::load(workspace).unwrap_or_default();
    if forced.is_none() && !loaded.autocompact {
        return false;
    }
    let context = session::context_after_summary(history);
    let used: usize = context.iter().map(|m| cascade_cli::context::tokens(&m.content) + 4).sum();
    if context.len() <= KEEP_RECENT + if forced.is_some() { 0 } else { 2 }
        || (forced.is_none() && used < gauge(window, used, loaded.compact_threshold).compact_at)
    {
        return false;
    }
    let keep = KEEP_RECENT.min(context.len() - 1);
    let older = &context[..context.len() - keep];
    // Small on purpose: older detail stays searchable, and context::pack brings back the parts a new message needs.
    let summary_tokens = (window / 64).clamp(400, 1_200);
    let budget_chars = window.saturating_sub(summary_tokens + 1_024).max(2_048) * 3;
    let transcript = fit_transcript(older, budget_chars);
    let backend = match backend.clone() {
        Backend::Local { path, mut settings } => {
            settings.max_tokens = summary_tokens;
            settings.think = Some(false);
            settings.sampling.temperature = 0.0;
            Backend::Local { path, settings }
        }
        Backend::Provider { id, model, .. } => Backend::Provider {
            id,
            model,
            options: cascade_cli::api::AskOptions {
                max_tokens: Some(summary_tokens as u32),
                temperature: Some(0.0),
                ..Default::default()
            },
        },
    };
    let focus = forced
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(|f| format!("Keep extra detail about: {f}\n\n"))
        .unwrap_or_default();
    let prompt =
        format!("{focus}{}{transcript}", COMPACTION_PROMPT.replace("{words}", &(summary_tokens / 2).to_string()));
    let Ok(mut turn) = Turn::with_backend(workspace, backend, false, "", Vec::new(), &prompt) else { return false };
    let Ok(Step::Reply(summary)) = turn.advance().await else { return false };
    let mut summary = cascade_cli::tools::agent::take_thinking(&summary).1.trim().to_string();
    if summary.is_empty() {
        return false;
    }
    // The digest also goes into the project's memory, so the next chat in this project starts with it after /clear.
    if cascade_cli::features::enabled(workspace, "assistant.project_memory")
        && !session::load(workspace, session_id).is_ok_and(|s| s.temporary)
    {
        let root = session::load(workspace, session_id)
            .ok()
            .and_then(|s| s.project)
            .map(|id| cascade_cli::projects::memory_root(workspace, &id));
        let _ = cascade_cli::brain::record_session(root.as_deref().unwrap_or(workspace), &summary);
    }
    if mode == "code" && cascade_cli::features::enabled(workspace, "tool.code_graph") {
        let workspace = workspace.to_path_buf();
        if let Ok(Ok(map)) = tokio::task::spawn_blocking(move || cascade_cli::codegraph::map(&workspace, 700)).await {
            summary.push_str("\n\n## Codebase map\n");
            summary.push_str(map.trim());
        }
    }
    let keep_from = start_of_last_shown(history, keep);
    let replaced = keep_from;
    let updated = session::update(workspace, session_id, |current| {
        let at = start_of_last_shown(&current.messages, keep);
        let mut message = session::Message::new(session::SUMMARY_ROLE, summary.clone());
        message.model = Some("compaction".into());
        current.messages.insert(at, message);
    });
    if updated.is_ok() {
        let mut message = session::Message::new(session::SUMMARY_ROLE, summary.clone());
        message.model = Some("compaction".into());
        history.insert(keep_from, message);
        let _ = events::append(
            workspace,
            session_id,
            events::Event::new(events::Kind::Compacted, format!("{replaced} earlier messages"), summary),
        );
    }
    updated.is_ok()
}

/// Where the last `keep` shown messages begin, so tool notes between them stay with them.
fn start_of_last_shown(messages: &[session::Message], keep: usize) -> usize {
    let mut seen = 0;
    for (at, message) in messages.iter().enumerate().rev() {
        if session::is_shown(&message.role) {
            seen += 1;
            if seen == keep {
                return at;
            }
        }
    }
    messages.len().saturating_sub(keep)
}

/// The older talk as the summarizer reads it: long messages keep their start and end, and if it is still too long the start of the conversation and its newest part both stay.
fn fit_transcript(older: &[session::Message], budget: usize) -> String {
    let shortened: Vec<session::Message> = older
        .iter()
        .map(|m| {
            let count = m.content.chars().count();
            if count <= MESSAGE_CHARS {
                return m.clone();
            }
            let head: String = m.content.chars().take(MESSAGE_CHARS * 2 / 3).collect();
            let tail: String = m.content.chars().skip(count - MESSAGE_CHARS / 3).collect();
            let mut out = m.clone();
            out.content = format!("{head}\n[... {} characters left out ...]\n{tail}", count - MESSAGE_CHARS);
            out
        })
        .collect();
    let text = session::transcript(&shortened);
    let count = text.chars().count();
    if count <= budget {
        return text;
    }
    let head: String = text.chars().take(budget / 4).collect();
    let tail: String = text.chars().skip(count - budget * 3 / 4).collect();
    format!("{head}\n\n[... middle of the conversation left out ...]\n\n{tail}")
}

fn window_for(workspace: &Path, model_ref: &str, loaded: &config::CascadeConfig) -> usize {
    match cascade_cli::model::adapter::capabilities_of(workspace, model_ref) {
        Ok(capabilities) if capabilities.context > 0 => capabilities.context.min(if loaded.context_window > 0 {
            loaded.context_window.max(1024)
        } else {
            usize::MAX
        }),
        _ => loaded.context_window.max(1024),
    }
}

fn expanded_history(workspace: &Path, session_id: &str) -> Result<Vec<session::Message>, String> {
    let mut history = session::load(workspace, session_id).map_err(|e| format!("{e:#}"))?.messages;
    for message in history.iter_mut() {
        message.content = session::expanded_content(message);
    }
    Ok(history)
}

/// The model to measure or compact with when the composer is set to Auto.
fn concrete(workspace: &Path, session_id: Option<&str>, model: String) -> String {
    if model != cascade_cli::model::router::AUTO {
        return model;
    }
    session_id
        .and_then(|id| session::load(workspace, id).ok())
        .and_then(|s| s.model)
        .filter(|m| m != cascade_cli::model::router::AUTO)
        .or_else(|| cascade_cli::model::router::standing(workspace))
        .unwrap_or(model)
}

pub async fn compact_now(
    session_id: String,
    model: String,
    mode: String,
    focus: Option<String>,
) -> Result<bool, String> {
    let workspace = workspace().map_err(|e| format!("{e:#}"))?;
    let model = concrete(&workspace, Some(&session_id), model);
    skills::validate_mode(&mode).map_err(|e| format!("{e:#}"))?;
    let mut history = expanded_history(&workspace, &session_id)?;
    let (backend, model_ref) =
        resolve_backend(&workspace, &model, false, config::Effort::Low).map_err(|e| format!("{e:#}"))?;
    let loaded = config::load(&workspace).unwrap_or_default();
    let window = window_for(&workspace, &model_ref, &loaded);
    Ok(compact(&workspace, &session_id, &backend, &mut history, window, &mode, Some(focus.as_deref().unwrap_or("")))
        .await)
}

#[derive(Debug, Serialize)]
pub struct ContextPart {
    pub key: &'static str,
    pub label: &'static str,
    pub tokens: usize,
    pub hint: String,
}

#[derive(Debug, Serialize)]
pub struct LargeMessage {
    pub index: usize,
    pub role: String,
    pub tokens: usize,
    pub preview: String,
}

#[derive(Debug, Serialize)]
pub struct ContextUsage {
    pub gauge: Gauge,
    pub system: usize,
    pub summary: usize,
    pub messages: usize,
    pub message_count: usize,
    pub project_notes: bool,
    /// Where every token of the next request goes, in the order the model reads them.
    pub parts: Vec<ContextPart>,
    pub largest: Vec<LargeMessage>,
    pub images: usize,
    pub free: usize,
}

/// Enables the same tools `send` would for this mode and session, so their guides can be measured.
fn enable_tools(turn: &mut Turn, workspace: &Path, mode: &str, session_id: Option<&str>) {
    turn.enable_code_graph();
    let project = session_id.and_then(|id| session::load(workspace, id).ok()).and_then(|s| s.project);
    turn.enable_memory_at(project.as_deref().map(|id| cascade_cli::projects::memory_root(workspace, id)).as_deref());
    turn.enable_subagents();
    turn.enable_browser();
    if let Some(id) = session_id {
        turn.set_session(id);
    }
    turn.enable_voice();
    if matches!(mode, "chat" | "cowork") {
        turn.enable_computer();
    }
    if let Some(id) = session_id
        && (cascade_cli::meshes::list(workspace, id).is_ok_and(|m| !m.is_empty())
            || cascade_cli::gallery::list(workspace, id).is_ok_and(|m| !m.is_empty()))
    {
        turn.enable_mesh_build();
    }
    if matches!(mode, "code" | "cowork") {
        turn.enable_work();
    }
}

pub fn context_usage(session_id: Option<String>, model: String, mode: String) -> Result<ContextUsage, String> {
    use cascade_cli::context::tokens;
    let workspace = workspace().map_err(|e| format!("{e:#}"))?;
    let model = concrete(&workspace, session_id.as_deref(), model);
    let system = skills::system_instructions(&workspace, &mode).map_err(|e| format!("{e:#}"))?;
    let raw = match &session_id {
        Some(id) => session::load(&workspace, id).map_err(|e| format!("{e:#}"))?.messages,
        None => Vec::new(),
    };
    let start = raw.iter().rposition(|m| m.role == session::SUMMARY_ROLE).unwrap_or(0);
    let live = &raw[start..];
    let count = |text: &str| tokens(text) + 4;
    let summary: usize = live.iter().filter(|m| m.role == session::SUMMARY_ROLE).map(|m| count(&m.content)).sum();
    let mut by_role = [0usize; 3];
    let mut files = 0usize;
    let mut images = 0usize;
    let mut largest = Vec::new();
    for (offset, message) in live.iter().enumerate().filter(|(_, m)| session::is_shown(&m.role)) {
        let own = count(&message.content);
        let expanded = count(&session::expanded_content(message));
        files += expanded.saturating_sub(own);
        images += message.files.iter().filter(|f| f.blob.is_some()).count();
        let slot = match message.role.as_str() {
            "user" | "you" => 0,
            "assistant" => 1,
            _ => 2,
        };
        by_role[slot] += own;
        let preview: String =
            message.content.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(90).collect();
        largest.push(LargeMessage { index: start + offset, role: message.role.clone(), tokens: expanded, preview });
    }
    largest.sort_by_key(|l| std::cmp::Reverse(l.tokens));
    largest.truncate(5);
    let messages = by_role.iter().sum::<usize>() + files;
    let loaded = config::load(&workspace).unwrap_or_default();

    let base = cascade_cli::prompts::base(&workspace).map(tokens).unwrap_or(0);
    let notes = cascade_cli::prompts::project_notes(&workspace).map(|n| tokens(&n)).unwrap_or(0);
    let mode_tokens = tokens(&system).saturating_sub(base + notes);
    let guides = cascade_cli::prompts::artifacts(&workspace).map(tokens).unwrap_or(0)
        + cascade_cli::prompts::widgets(&workspace).map(tokens).unwrap_or(0);
    let safety = if loaded.safety { tokens(SAFETY_INSTRUCTION) } else { 0 };
    let style = cascade_cli::prompts::style(&workspace, &loaded.style).map(|s| tokens(&s)).unwrap_or(0);
    let last_user =
        live.iter().rev().find(|m| m.role == "user" || m.role == "you").map(|m| m.content.clone()).unwrap_or_default();
    let recalled = cascade_cli::memory::recall(&workspace, &last_user, session_id.as_deref()).unwrap_or_default();
    let memory = cascade_cli::memory::context_block(&recalled).map(|b| tokens(&b)).unwrap_or(0);
    let tool_guides = resolve_backend(&workspace, &model, false, config::Effort::Medium)
        .ok()
        .and_then(|(backend, _)| Turn::with_backend(&workspace, backend, true, &system, Vec::new(), "").ok())
        .map(|mut turn| {
            enable_tools(&mut turn, &workspace, &mode, session_id.as_deref());
            tokens(turn.system()).saturating_sub(tokens(&system))
        })
        .unwrap_or(0);

    let part = |key, label, tokens, hint: &str| ContextPart { key, label, tokens, hint: hint.to_string() };
    let parts = vec![
        part("base", "Cascade instructions", base, "Cascade's own prompt: how to answer, cite and format."),
        part(
            "mode",
            "Mode instructions",
            mode_tokens,
            &format!("Instructions of the {mode} mode, yours if you edited them."),
        ),
        part("style", "Response style", style, &format!("The {} style.", loaded.style)),
        part("notes", "Project notes", notes, "CASCADE.md in the workspace root."),
        part(
            "tools",
            "Tool guides",
            tool_guides,
            "How to call the tools this mode can use: web, files, browser, code map, computer, 3D and media.",
        ),
        part(
            "guides",
            "Artifacts and widgets",
            guides,
            "How to write artifacts, charts, quizzes and other interactive blocks.",
        ),
        part("safety", "Safety rules", safety, "Kept on in Settings."),
        part("memory", "Memories", memory, &format!("{} saved memories match the last message.", recalled.len())),
        part("summary", "Summaries", summary, "Condensed earlier parts of this conversation."),
        part("user", "Your messages", by_role[0], "Text you wrote since the last summary."),
        part("assistant", "Replies", by_role[1], "The assistant's answers since the last summary."),
        part(
            "other",
            "Cascade notes",
            by_role[2],
            "Notes Cascade added to the conversation, such as finished background work.",
        ),
        part("files", "Attached files", files, "Text of files and documents attached to messages."),
    ];
    let used: usize = parts.iter().map(|p| p.tokens).sum();
    let window = window_for(&workspace, &model, &loaded);
    let gauge = gauge(window, used, loaded.compact_threshold);
    Ok(ContextUsage {
        free: (gauge.window - gauge.reserved).saturating_sub(used),
        gauge,
        system: base + mode_tokens + style + notes + tool_guides + guides + safety,
        summary,
        messages,
        message_count: live.iter().filter(|m| session::is_shown(&m.role)).count(),
        project_notes: notes > 0,
        parts,
        largest,
        images,
    })
}

struct Routing {
    reference: String,
    drop_images: bool,
    note: Option<String>,
}

fn route(workspace: &Path, preferred: &str, images: usize) -> Routing {
    use cascade_cli::model::{adapter, capability::FallbackPolicy};
    let fallback = config::load(workspace).map(|c| c.fallback_policy).unwrap_or_default();
    let vision = adapter::capabilities_of(workspace, preferred).map(|c| c.vision).unwrap_or(false);
    if images == 0 || vision {
        return Routing { reference: preferred.to_string(), drop_images: false, note: None };
    }
    if fallback == FallbackPolicy::Automatic
        && let Ok(selection) = adapter::route(workspace, preferred, &adapter::needs_for(images, false, false, 0))
        && selection.fallback
    {
        return Routing { reference: selection.reference, drop_images: false, note: Some(selection.reason) };
    }
    Routing {
        reference: preferred.to_string(),
        drop_images: true,
        note: Some(format!(
            "{preferred} cannot see images, so {images} image(s) were left out and the request continued as text"
        )),
    }
}

pub async fn send(app: AppHandle, request: SendRequest) -> Result<Started, String> {
    let workspace = workspace().map_err(|e| format!("{e:#}"))?;
    skills::validate_mode(&request.mode).map_err(|e| format!("{e:#}"))?;
    let prompt = request.prompt.trim().to_string();
    if prompt.is_empty() && request.files.is_empty() {
        return Err("a message needs text or an attachment".into());
    }
    if let Some(session_id) = &request.session_id
        && request.files.is_empty()
        && agent::wants_continue(&prompt)
        && let Some(turn) = RESUMES.claim_latest(session_id)
    {
        let updated = session::update(&workspace, session_id, |current| {
            current.messages.push(session::Message::new("user", prompt.clone()))
        })
        .map_err(|e| format!("{e:#}"))?;
        let model_ref = updated.model.clone().unwrap_or_else(|| request.model.clone());
        let loaded = config::load(&workspace).unwrap_or_default();
        let turn_id = random_id()?;
        let window = window_for(&workspace, &model_ref, &loaded);
        let _ = events::append(
            &workspace,
            session_id,
            events::Event::new(events::Kind::UserMessage, "resume", &prompt).in_turn(&turn_id),
        );
        spawn(app, workspace, session_id.clone(), turn_id.clone(), model_ref, turn, Start::Resume, None, None);
        return Ok(Started {
            turn_id,
            session: updated,
            gauge: gauge(window, 0, loaded.compact_threshold),
            speech: None,
            routed: None,
        });
    }
    if request.speak {
        cascade_cli::voice::check_speech(&workspace).map_err(|e| format!("{e:#}"))?;
    }
    let effort = parse_effort(request.effort.as_deref());
    let (attachments, images) = accept_files(&workspace, &request.files)?;
    let session_id = match &request.session_id {
        Some(id) => id.clone(),
        None => {
            let mut created = session::new("New chat", Some(request.model.clone()), request.mode.clone());
            created.project = request.project.clone().filter(|p| cascade_cli::projects::get(&workspace, p).is_ok());
            created.temporary = request.temporary;
            session::save(&workspace, &created).map_err(|e| format!("{e:#}"))?;
            created.id
        }
    };
    let loaded_session = session::load(&workspace, &session_id).map_err(|e| format!("{e:#}"))?;
    let project = loaded_session.project.clone();
    let temporary = loaded_session.temporary;
    let mut history = loaded_session.messages;
    let auto_title = config::load(&workspace).map(|c| c.auto_title).unwrap_or(true);
    let mut prompt = prompt;
    let mut attachments = attachments;
    let mut images = images;
    if request.regenerate {
        let last_user = history
            .iter()
            .rposition(|m| m.role == "user" || m.role == "you")
            .ok_or("there is no message to regenerate")?;
        prompt = history[last_user].content.clone();
        attachments = history[last_user].files.clone();
        images = Vec::new();
        for file in &attachments {
            if let Some(blob) = &file.blob {
                images.push(session::load_blob(&workspace, blob).map_err(|e| format!("{e:#}"))?.to_vec());
            }
        }
        history.truncate(last_user);
    }
    for message in history.iter_mut() {
        message.content = session::expanded_content(message);
    }
    let routed = if request.model == cascade_cli::model::router::AUTO {
        Some(
            cascade_cli::model::router::choose(&workspace, &prompt, images.len(), &request.mode)
                .await
                .map_err(|e| format!("{e:#}"))?,
        )
    } else {
        None
    };
    let preferred = routed.as_ref().map(|c| c.reference.as_str()).unwrap_or(&request.model);
    let routing = route(&workspace, preferred, images.len());
    let (mut backend, model_ref) =
        resolve_backend(&workspace, &routing.reference, request.think, effort).map_err(|e| format!("{e:#}"))?;
    let mut outgoing = session::Message::new("user", prompt.clone());
    outgoing.files = attachments.clone();
    let mut model_prompt = session::expanded_content(&outgoing);
    if routing.drop_images && !images.is_empty() {
        model_prompt.push_str(
            "

",
        );
        model_prompt.push_str(&cascade_cli::model::capability::text_only_note(images.len()));
        images.clear();
    }
    match &mut backend {
        Backend::Provider { options, .. } => {
            for (file, bytes) in attachments.iter().filter(|f| f.blob.is_some()).zip(images.iter()) {
                options.images.push(cascade_cli::api::ImageInput {
                    media_type: file.media_type.clone().unwrap_or_else(|| "image/png".into()),
                    data: bytes.clone(),
                });
            }
        }
        Backend::Local { .. } => {}
    }
    let local_images = if matches!(backend, Backend::Local { .. }) { images } else { Vec::new() };
    let regenerate = request.regenerate;
    let updated = session::update(&workspace, &session_id, |current| {
        if regenerate {
            if let Some(last_user) = current.messages.iter().rposition(|m| m.role == "user" || m.role == "you") {
                current.messages.truncate(last_user + 1);
            }
        } else {
            current.messages.push(outgoing.clone());
        }
        current.model = Some(model_ref.clone());
        if auto_title {
            session::retitle_if_default(current);
        }
    })
    .map_err(|e| format!("{e:#}"))?;
    let mut system = skills::system_instructions(&workspace, &request.mode).map_err(|e| format!("{e:#}"))?;
    let style = request.style.clone().unwrap_or_else(|| config::load(&workspace).map(|c| c.style).unwrap_or_default());
    if let Some(style) = cascade_cli::prompts::style(&workspace, &style) {
        system.push_str("\n\n");
        system.push_str(&style);
    }
    if let Some(project) = project.as_deref().and_then(|id| cascade_cli::projects::context(&workspace, id, &prompt)) {
        system.push_str("\n\n");
        system.push_str(&project);
    }
    if let Some(guidance) = cascade_cli::spaces::for_turn(
        &config::load(&workspace).unwrap_or_default().spaces,
        request.space.as_deref(),
        &prompt,
    ) {
        system.push_str("\n\n");
        system.push_str(&guidance);
    }
    let recalled = cascade_cli::memory::recall(&workspace, &prompt, Some(&session_id)).unwrap_or_default();
    let mut notes = cascade_cli::prompts::interjections(&workspace, &request.mode, &prompt);
    let builtin = cascade_cli::review::expand(&workspace, &prompt).await;
    if let Some(command) = builtin.or_else(|| cascade_cli::commands::expand(&workspace, &prompt)) {
        notes.insert(0, command);
    }
    if let Some(artifacts) = cascade_cli::prompts::artifacts(&workspace) {
        system = if system.is_empty() { artifacts.to_string() } else { format!("{system}\n\n{artifacts}") };
    }
    if let Some(widgets) = cascade_cli::prompts::widgets(&workspace) {
        system = if system.is_empty() { widgets.to_string() } else { format!("{system}\n\n{widgets}") };
        notes.push(format!("Local time now: {}", chrono::Local::now().format("%Y-%m-%d %H:%M, %A")));
    }
    if let Some(block) = cascade_cli::memory::context_block(&recalled) {
        notes.push(block);
    }
    let loaded = config::load(&workspace).unwrap_or_default();
    let window = window_for(&workspace, &model_ref, &loaded);
    compact(&workspace, &session_id, &backend, &mut history, window, &request.mode, None).await;
    let budget = window.saturating_sub(gauge(window, 0, loaded.compact_threshold).reserved).max(512);
    let pending: usize = cascade_cli::context::tokens(&system)
        + cascade_cli::context::tokens(&model_prompt)
        + session::context_after_summary(&history)
            .iter()
            .map(|m| cascade_cli::context::tokens(&m.content) + 4)
            .sum::<usize>();
    if gauge(window, pending, loaded.compact_threshold).wrapping_up {
        notes.push(WRAP_UP_NOTE.to_string());
    }
    let model_prompt = cascade_cli::prompts::attach(&model_prompt, &notes);
    let packed = cascade_cli::context::pack(&system, &history, &[], &model_prompt, budget);
    if let Some(block) = &packed.recalled {
        if !system.is_empty() {
            system.push_str("\n\n");
        }
        system.push_str(block);
    }
    let history = packed.messages;
    let meter = Meter {
        mode: request.mode.clone(),
        input_tokens: (cascade_cli::context::tokens(&system)
            + cascade_cli::context::tokens(&model_prompt)
            + history.iter().map(|m| cascade_cli::context::tokens(&m.content)).sum::<usize>())
            as u64,
        images: attachments.iter().filter(|a| a.blob.is_some()).count() as u32,
    };
    let meter_gauge = gauge(window, meter.input_tokens as usize, loaded.compact_threshold);
    // A temporary chat leaves nothing behind, memories included.
    let extraction = if temporary { None } else { memory_backend(&backend, &request.mode, &prompt) };
    if config::load(&workspace).map(|c| c.safety).unwrap_or(true) {
        if !system.is_empty() {
            system.push_str("\n\n");
        }
        system.push_str(SAFETY_INSTRUCTION);
    }
    let search = request.search && network::load(&workspace).map(|p| p.mode != network::Mode::Deny).unwrap_or(false);
    let mut turn = Turn::with_backend(&workspace, backend, search, &system, history, &model_prompt)
        .map_err(|e| format!("{e:#}"))?;
    turn.enable_code_graph();
    turn.enable_memory_at(project.as_deref().map(|id| cascade_cli::projects::memory_root(&workspace, id)).as_deref());
    turn.enable_subagents();
    turn.enable_browser();
    turn.set_session(&session_id);
    turn.enable_voice();
    if matches!(request.mode.as_str(), "chat" | "cowork") {
        turn.enable_computer();
    }
    if cascade_cli::prompts::wants_3d(&prompt)
        || cascade_cli::prompts::wants_media(&prompt)
        || cascade_cli::meshes::list(&workspace, &session_id).is_ok_and(|m| !m.is_empty())
        || cascade_cli::gallery::list(&workspace, &session_id).is_ok_and(|m| !m.is_empty())
    {
        turn.enable_mesh_build();
    }
    if matches!(request.mode.as_str(), "code" | "cowork") {
        turn.enable_work();
    }
    turn.attach_images(local_images);
    let turn_id = random_id()?;
    let log = |event: events::Event| {
        let _ = events::append(&workspace, &session_id, event.in_turn(&turn_id));
    };
    log(events::Event::new(
        events::Kind::UserMessage,
        if request.regenerate { "regenerated" } else { "composer" },
        &model_prompt,
    ));
    log(events::Event::new(events::Kind::SystemPrompt, &request.mode, &system).by_model(&model_ref));
    for memory in &recalled {
        log(events::Event::new(events::Kind::MemoryRecalled, &memory.source, &memory.text));
    }
    if let Some(choice) = &routed {
        log(events::Event::new(
            events::Kind::ModelRouted,
            "auto",
            format!("Auto picked {} ({}): {}", choice.reference, choice.by, choice.reason),
        )
        .by_model(&model_ref));
    }
    if let Some(note) = &routing.note {
        log(events::Event::new(events::Kind::ModelRouted, &request.model, note).by_model(&model_ref));
    }
    if !recalled.is_empty() {
        RECALLED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(turn_id.clone(), (prompt.clone(), recalled.clone()));
    }
    let speech = if request.speak {
        Some(crate::speech::start(&app, workspace.clone(), &session_id, Some(&turn_id))?.id.clone())
    } else {
        None
    };
    spawn(app, workspace, session_id, turn_id.clone(), model_ref, turn, Start::Fresh, extraction, Some(meter));
    Ok(Started { turn_id, session: updated, gauge: meter_gauge, speech, routed })
}

fn accept_files(workspace: &Path, files: &[FileInput]) -> Result<(Vec<Attachment>, Vec<Vec<u8>>), String> {
    let mut attachments = Vec::with_capacity(files.len());
    let mut images = Vec::new();
    let mut text_total = 0usize;
    for file in files {
        let name: String = file.name.chars().filter(|c| !c.is_control()).take(200).collect();
        match (&file.text, &file.data) {
            (Some(text), _) => {
                if text.len() > MAX_TEXT_FILE_BYTES {
                    return Err(format!(
                        "{name} is larger than {} KiB; attach a smaller text file",
                        MAX_TEXT_FILE_BYTES / 1024
                    ));
                }
                text_total += text.len();
                if text_total > MAX_TEXT_TOTAL_BYTES {
                    return Err(format!("attached text files exceed {} MiB in total", MAX_TEXT_TOTAL_BYTES >> 20));
                }
                attachments.push(Attachment {
                    name,
                    kind: "file".into(),
                    text: Some(text.clone()),
                    blob: None,
                    media_type: None,
                });
            }
            (None, Some(data)) => {
                let media_type = file.media_type.clone().unwrap_or_default();
                if !cascade_cli::api::IMAGE_TYPES.contains(&media_type.as_str()) {
                    let (text, pictures) = read_document(workspace, &name, data)?;
                    text_total += text.len();
                    if text_total > MAX_TEXT_TOTAL_BYTES {
                        return Err(format!(
                            "attached documents exceed {} MiB of text in total",
                            MAX_TEXT_TOTAL_BYTES >> 20
                        ));
                    }
                    if !text.trim().is_empty() {
                        attachments.push(Attachment {
                            name: name.clone(),
                            kind: "file".into(),
                            text: Some(text),
                            blob: None,
                            media_type: Some(media_type),
                        });
                    }
                    for (index, bytes) in pictures.into_iter().enumerate() {
                        if images.len() >= cascade_cli::engine::service::MAX_IMAGES {
                            break;
                        }
                        let blob = session::save_blob(workspace, &bytes).map_err(|e| format!("{e:#}"))?;
                        attachments.push(Attachment {
                            name: format!("{name} picture {}", index + 1),
                            kind: "image".into(),
                            text: None,
                            blob: Some(blob),
                            media_type: Some("image/jpeg".into()),
                        });
                        images.push(bytes);
                    }
                    continue;
                }
                if data.len() > cascade_cli::api::MAX_IMAGE_BYTES / 3 * 4 + 8 {
                    return Err(format!("{name} is larger than {} MiB", cascade_cli::api::MAX_IMAGE_BYTES >> 20));
                }
                let bytes = cascade_cli::api::base64_decode(data).map_err(|e| format!("{name}: {e:#}"))?;
                cascade_cli::vision::media::decode_image(&bytes).map_err(|e| format!("{name}: {e:#}"))?;
                if images.len() >= cascade_cli::engine::service::MAX_IMAGES {
                    return Err(format!(
                        "at most {} images can be attached to one message",
                        cascade_cli::engine::service::MAX_IMAGES
                    ));
                }
                let blob = session::save_blob(workspace, &bytes).map_err(|e| format!("{e:#}"))?;
                attachments.push(Attachment {
                    name,
                    kind: "image".into(),
                    text: None,
                    blob: Some(blob),
                    media_type: Some(media_type),
                });
                images.push(bytes);
            }
            (None, None) => return Err(format!("{name} arrived without its contents")),
        }
    }
    Ok((attachments, images))
}

fn read_document(workspace: &Path, name: &str, data: &str) -> Result<(String, Vec<Vec<u8>>), String> {
    if !cascade_cli::features::enabled(workspace, "tool.documents") {
        return Err(format!("{name} is a document, and reading documents is turned off"));
    }
    if data.len() > MAX_DOCUMENT_BYTES / 3 * 4 + 8 {
        return Err(format!("{name} is larger than {} MiB", MAX_DOCUMENT_BYTES >> 20));
    }
    let bytes = cascade_cli::api::base64_decode(data).map_err(|e| format!("{name}: {e:#}"))?;
    let document = cascade_cli::documents::parse(name, &bytes).map_err(|e| format!("{name}: {e:#}"))?;
    let pictures: Vec<Vec<u8>> =
        if document.kind == cascade_cli::documents::Kind::Image || document.text().trim().is_empty() {
            document.images.iter().take(4).map(|i| i.data.clone()).collect()
        } else {
            Vec::new()
        };
    let mut text = document.text();
    let mut notes: Vec<String> = document.warnings.clone();
    if text.len() > MAX_TEXT_FILE_BYTES {
        let mut cut = MAX_TEXT_FILE_BYTES;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        notes.push(format!("only the first {} KiB of text are included", MAX_TEXT_FILE_BYTES / 1024));
    } else if document.truncated {
        notes.push("the document was longer than Cascade reads, so the end is missing".into());
    }
    if text.trim().is_empty() && pictures.is_empty() {
        notes.push("no text was found; it may be a scanned document".into());
    }
    if !notes.is_empty() {
        text.push_str(&format!("\n\n[{}]", notes.join("; ")));
    }
    Ok((text, pictures))
}

pub fn answer(
    app: AppHandle,
    turn_id: String,
    session_id: String,
    approval_id: String,
    allow: bool,
) -> Result<(), String> {
    let workspace = workspace().map_err(|e| format!("{e:#}"))?;
    let turn = APPROVALS.claim(&approval_id, &session_id).map_err(|e| format!("{e:#}"))?;
    let _ = events::append(
        &workspace,
        &session_id,
        events::Event::new(events::Kind::Approval, if allow { "allowed" } else { "declined" }, "").in_turn(&turn_id),
    );
    let model_ref = session::load(&workspace, &session_id).ok().and_then(|s| s.model).unwrap_or_default();
    spawn(app, workspace, session_id, turn_id, model_ref, turn, Start::Answer(allow), None, None);
    Ok(())
}

pub struct Extraction {
    backend: Backend,
    source: String,
    message: String,
}

fn memory_backend(backend: &Backend, mode: &str, prompt: &str) -> Option<Extraction> {
    if !cascade_cli::memory::worth_extracting(prompt) {
        return None;
    }
    let backend = match backend.clone() {
        Backend::Local { path, mut settings } => {
            settings.max_tokens = 160;
            settings.think = Some(false);
            settings.sampling.temperature = 0.0;
            Backend::Local { path, settings }
        }
        Backend::Provider { id, model, .. } => Backend::Provider {
            id,
            model,
            options: cascade_cli::api::AskOptions {
                max_tokens: Some(200),
                temperature: Some(0.0),
                top_p: None,
                reasoning: None,
                images: Vec::new(),
                tools: Vec::new(),
            },
        },
    };
    let source = match mode {
        "code" => "Code",
        "cowork" => "Cowork",
        _ => "Chat",
    }
    .to_string();
    Some(Extraction { backend, source, message: prompt.to_string() })
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryEvent {
    pub session_id: String,
    pub saved: Vec<cascade_cli::memory::Memory>,
}

async fn extract_memories(app: &AppHandle, workspace: &Path, session_id: &str, job: Extraction) {
    let Ok(store) = cascade_cli::memory::load(workspace) else { return };
    if !store.settings.enabled || !store.settings.create_from_chats {
        return;
    }
    let prompt = format!("{}{}", cascade_cli::memory::EXTRACTION_PROMPT, job.message);
    let Ok(mut turn) = Turn::with_backend(workspace, job.backend, false, "", Vec::new(), &prompt) else { return };
    let Ok(Step::Reply(reply)) = turn.advance().await else { return };
    let reply = cascade_cli::tools::agent::take_thinking(&reply).1;
    let mut saved = Vec::new();
    for fact in cascade_cli::memory::parse_extraction(&reply) {
        if !cascade_cli::memory::grounded(&job.message, &fact) || cascade_cli::memory::is_duplicate(workspace, &fact) {
            continue;
        }
        if let Ok(memory) = cascade_cli::memory::add(workspace, None, &fact, &job.source, Some(session_id)) {
            saved.push(memory);
        }
    }
    if !saved.is_empty() {
        let _ = app.emit("cascade://memory", MemoryEvent { session_id: session_id.to_string(), saved });
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn(
    app: AppHandle,
    workspace: PathBuf,
    session_id: String,
    turn_id: String,
    model_ref: String,
    mut turn: Turn,
    start: Start,
    extraction: Option<Extraction>,
    meter: Option<Meter>,
) {
    let emit_app = app.clone();
    let emit_turn = turn_id.clone();
    let emit_session = session_id.clone();
    let loaded = config::load(&workspace).unwrap_or_default();
    let streaming = loaded.streaming;
    let safety = loaded.safety;
    let scanner = Arc::new(cascade_cli::security::leak::Scanner::for_workspace(&workspace));
    let emit_scanner = scanner.clone();
    let seen = Arc::new(Mutex::new(String::new()));
    let thought = Arc::new(Mutex::new(None::<f64>));
    let emit_thought = thought.clone();
    let clock = Instant::now();
    let speaker = crate::speech::for_turn(&turn_id);
    let emit_speaker = speaker.clone();
    turn.listen(Arc::new(move |item| {
        let mut payload = event(&emit_turn, &emit_session, "round");
        let mut text_so_far = seen.lock().unwrap_or_else(|e| e.into_inner());
        match item {
            Stream::Round => {
                text_so_far.clear();
                if let Some(speaker) = &emit_speaker {
                    speaker.reset();
                }
            }
            Stream::Results(_) => return,
            Stream::Tasks(items) => {
                payload.kind = "tasks";
                payload.tasks = Some(items);
            }
            Stream::Background(running) => {
                payload.kind = "background";
                payload.background = Some(running);
            }
            Stream::Text(text) => {
                if let Some(speaker) = &emit_speaker {
                    speaker.feed(&text);
                }
                text_so_far.push_str(&text);
                if text_so_far.contains("</think>") {
                    let mut slot = emit_thought.lock().unwrap_or_else(|e| e.into_inner());
                    if slot.is_none() {
                        *slot = Some(clock.elapsed().as_secs_f64());
                    }
                }
                if !streaming {
                    return;
                }
                if safety {
                    payload.kind = "snapshot";
                    payload.text = Some(emit_scanner.redact(&text_so_far).0);
                } else {
                    payload.kind = "token";
                    payload.text = Some(text);
                }
            }
        }
        drop(text_so_far);
        let _ = emit_app.emit(TURN_EVENT, payload);
    }));
    register(&turn_id, turn.cancel_handle());
    tauri::async_runtime::spawn(cascade_cli::network::firewall::within(
        cascade_cli::network::firewall::Part::Assistant,
        async move {
            let started = Instant::now();
            // A mark that outlives this turn means Cascade died during it; the next start writes a wrap-up note.
            let _ = cascade_cli::wrapup::begin(&workspace, &session_id);
            let step = {
                use futures_util::FutureExt;
                let running = match start {
                    Start::Answer(allow) => std::panic::AssertUnwindSafe(turn.answer(allow)).catch_unwind().await,
                    Start::Fresh => std::panic::AssertUnwindSafe(turn.advance()).catch_unwind().await,
                    Start::Resume => std::panic::AssertUnwindSafe(turn.resume()).catch_unwind().await,
                };
                match running {
                    Ok(step) => step,
                    Err(panic) => {
                        let detail = panic
                            .downcast_ref::<String>()
                            .cloned()
                            .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                            .unwrap_or_else(|| "an internal fault".into());
                        Ok(Step::Paused(turn.interrupted(format!("Cascade hit an internal fault ({detail})"))))
                    }
                }
            };
            let activity = turn.activity().to_vec();
            let used = turn.used();
            for item in &activity {
                let _ = events::append(
                    &workspace,
                    &session_id,
                    events::Event::new(
                        events::Kind::ToolRequest,
                        item.tool,
                        format!("{} [{}]", item.outgoing.join(" "), item.decision),
                    )
                    .in_turn(&turn_id),
                );
            }
            let cancelled = turn.cancelled();
            let mut payload = event(&turn_id, &session_id, "done");
            payload.activity = activity;
            let points = turn.restore_points();
            let memos: String = turn.voice_memos().iter().map(|id| format!("\n\n```voice\n{id}\n```")).collect();
            let (step, turn) = match step {
                Ok(Step::Paused(pause)) => {
                    let _ = events::append(
                        &workspace,
                        &session_id,
                        events::Event::new(
                            events::Kind::Error,
                            if pause.fatal { "interrupted" } else { "paused" },
                            &pause.reason,
                        )
                        .in_turn(&turn_id),
                    );
                    let message = pause.message();
                    if let Err(error) = RESUMES.park(&session_id, turn) {
                        let _ = events::append(
                            &workspace,
                            &session_id,
                            events::Event::new(events::Kind::Error, "resume", format!("{error:#}")).in_turn(&turn_id),
                        );
                    }
                    (Ok(Step::Reply(message)), None)
                }
                other => (other, Some(turn)),
            };
            match step {
                Ok(Step::Reply(raw)) => {
                    let reply = if safety { scanner.redact(&raw).0 } else { raw.clone() };
                    let thinking = split_thinking(&reply);
                    let seconds = thought
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .or_else(|| thinking.is_some().then(|| started.elapsed().as_secs_f64()));
                    let thoughts = thinking.as_ref().map(|(head, _)| head.clone()).filter(|head| !head.is_empty());
                    let mut visible = thinking.map(|(_, answer)| answer).unwrap_or_else(|| reply.clone());
                    let mut saved = Err(anyhow::anyhow!("the reply was not saved"));
                    crate::speech::settle(
                        &turn_id,
                        &raw,
                        |text| if safety { scanner.redact(text).0 } else { text.to_string() },
                        |cut| {
                            if let Some(cut) = cut {
                                visible = cut;
                            }
                            if !memos.is_empty() && !visible.contains("```voice") {
                                visible = format!("{}{memos}", visible.trim_end());
                            }
                            saved = session::update(&workspace, &session_id, |current| {
                                let mut message = session::Message::new("assistant", visible.clone());
                                message.model = Some(model_ref.clone());
                                message.thought_seconds = seconds;
                                message.thinking = thoughts.clone();
                                message.restore_points = points.clone();
                                message.used = used.clone();
                                current.messages.push(message);
                            });
                            saved.is_ok().then(|| visible.clone())
                        },
                    );
                    if let Some(speaker) = &speaker {
                        if cancelled { speaker.stop() } else { speaker.finish() }
                    }
                    let learned =
                        RECALLED.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(&turn_id));
                    if let Some((asked, recalled)) = learned
                        && saved.is_ok()
                        && !cancelled
                    {
                        let (workspace, reply) = (workspace.clone(), visible.clone());
                        tauri::async_runtime::spawn_blocking(move || {
                            cascade_cli::memory::neural::feedback(&workspace, &asked, &recalled, &reply)
                        });
                    }
                    if saved.is_ok() && !cancelled {
                        let _ = cascade_cli::study::absorb(&workspace, &session_id, &visible);
                        if cascade_cli::features::enabled(&workspace, "tool.artifacts") {
                            let _ = cascade_cli::artifacts::absorb(&workspace, &session_id, &visible);
                        }
                    }
                    match saved {
                        Ok(value) => payload.session = Some(session::SessionSummary::from(&value)),
                        Err(error) => payload.error = Some(format!("{error:#}")),
                    }
                    payload.kind = if cancelled { "cancelled" } else { "done" };
                    let _ = events::append(
                        &workspace,
                        &session_id,
                        events::Event::new(
                            events::Kind::ModelReply,
                            if cancelled { "stopped" } else { "complete" },
                            &visible,
                        )
                        .in_turn(&turn_id)
                        .by_model(&model_ref),
                    );
                    payload.text = Some(visible);
                    payload.thought_seconds = seconds;
                    payload.thinking = thoughts;
                    unregister(&turn_id);
                }
                Ok(Step::Paused(pause)) => {
                    unregister(&turn_id);
                    payload.kind = "error";
                    payload.error = Some(pause.reason);
                }
                Ok(Step::Approval(requests)) => {
                    unregister(&turn_id);
                    let Some(turn) = turn else { return };
                    match APPROVALS.park(&session_id, turn) {
                        Ok(id) => {
                            let outgoing: Vec<String> =
                                requests.iter().map(|r| format!("{} {}", r.tool, r.outgoing.join(" "))).collect();
                            let _ = events::append(
                                &workspace,
                                &session_id,
                                events::Event::new(events::Kind::Approval, "waiting", outgoing.join("\n"))
                                    .in_turn(&turn_id),
                            );
                            payload.kind = "approval";
                            payload.approval = Some(ApprovalPrompt { id, requests });
                        }
                        Err(error) => {
                            payload.kind = "error";
                            payload.error = Some(format!("{error:#}"));
                        }
                    }
                }
                Err(error) => {
                    unregister(&turn_id);
                    crate::speech::discard(&turn_id);
                    if let Some(speaker) = &speaker {
                        speaker.stop();
                    }
                    payload.kind = if cancelled { "cancelled" } else { "error" };
                    let message = format!("{error:#}");
                    let _ = events::append(
                        &workspace,
                        &session_id,
                        events::Event::new(events::Kind::Error, "turn", &message).in_turn(&turn_id),
                    );
                    payload.error = Some(message);
                }
            }
            let finished = payload.kind == "done";
            if payload.kind != "approval" {
                let meter = meter.unwrap_or_else(|| Meter {
                    mode: session::load(&workspace, &session_id).map(|s| s.mode).unwrap_or_default(),
                    input_tokens: 0,
                    images: 0,
                });
                let usage = cascade_cli::stats::Usage {
                    at: chrono::Utc::now(),
                    model: model_ref.clone(),
                    mode: meter.mode,
                    input_tokens: meter.input_tokens,
                    output_tokens: payload.text.as_deref().map(cascade_cli::context::tokens).unwrap_or(0) as u64,
                    seconds: started.elapsed().as_secs_f64(),
                    ok: finished,
                    images: meter.images,
                    tools: payload.activity.len() as u32,
                };
                let _ = cascade_cli::stats::record(&workspace, &usage);
            }
            cascade_cli::wrapup::finish(&workspace, &session_id);
            let _ = app.emit(TURN_EVENT, payload);
            if finished && let Some(job) = extraction {
                extract_memories(&app, &workspace, &session_id, job).await;
            }
        },
    ));
}

#[derive(Debug, Serialize)]
pub struct NativeVoice {
    pub session: session::Session,
    pub transcript: String,
    pub audio: String,
    pub media_type: String,
}

/// Whether a model reference is a provider model that hears and speaks for itself.
pub fn speaks_natively(model: &str) -> Option<(&str, &str)> {
    let (provider, name) = model.strip_prefix("provider:")?.split_once(':')?;
    cascade_cli::model::capability::speaks_natively(name).then_some((provider, name))
}

/// One voice-to-voice exchange with a model that hears and speaks itself: the recording goes to the
/// model as audio and its spoken answer comes back as audio, with no speech-to-text or
/// text-to-speech in between. Both recordings are kept with the chat; the reply's own transcript is
/// the message text.
pub async fn voice_native(
    session_id: Option<String>,
    model: String,
    mode: String,
    audio: String,
    voice: Option<String>,
) -> Result<NativeVoice, String> {
    let fail = |e: anyhow::Error| format!("{e:#}");
    let workspace = workspace().map_err(fail)?;
    skills::validate_mode(&mode).map_err(fail)?;
    let (provider, name) = speaks_natively(&model)
        .ok_or("this model does not speak natively; voice goes through speech-to-text instead")?;
    if audio.len() > cascade_cli::api::MAX_AUDIO_BYTES / 3 * 4 + 8 {
        return Err("the recording is too long".into());
    }
    let wav = cascade_cli::api::base64_decode(&audio).map_err(fail)?;
    let session_id = match session_id {
        Some(id) => id,
        None => {
            let created = session::new("Voice chat", Some(model.clone()), mode.clone());
            session::save(&workspace, &created).map_err(fail)?;
            created.id
        }
    };
    let history = expanded_history(&workspace, &session_id)?;
    let loaded = config::load(&workspace).unwrap_or_default();
    let mut system = skills::system_instructions(&workspace, &mode).map_err(fail)?;
    if let Some(style) = cascade_cli::prompts::style(&workspace, &loaded.style) {
        system.push_str("\n\n");
        system.push_str(&style);
    }
    system.push_str("\n\nThis is a spoken conversation: answer the way a person talks, briefly and naturally, without Markdown, lists or code blocks.");
    if loaded.safety {
        system.push_str("\n\n");
        system.push_str(SAFETY_INSTRUCTION);
    }
    let started = Instant::now();
    let reply = cascade_cli::api::converse_audio(
        &workspace,
        Some(provider),
        name,
        &system,
        &history,
        &wav,
        voice.as_deref().unwrap_or("alloy"),
    )
    .await
    .map_err(fail)?;
    let heard =
        cascade_cli::gallery::add_clip_bytes(&workspace, &session_id, &wav, "wav", "Your voice", "").map_err(fail)?;
    let said = cascade_cli::gallery::add_clip_bytes(
        &workspace,
        &session_id,
        &reply.audio,
        "wav",
        "Spoken reply",
        &reply.transcript,
    )
    .map_err(fail)?;
    let transcript = reply.transcript.clone();
    let updated = session::update(&workspace, &session_id, |current| {
        current.messages.push(session::Message::new("user", format!("Voice message\n\n```voice\n{}\n```", heard.id)));
        let mut answer =
            session::Message::new("assistant", format!("{}\n\n```voice\n{}\n```", transcript.trim(), said.id));
        answer.model = Some(model.clone());
        current.messages.push(answer);
        current.model = Some(model.clone());
    })
    .map_err(fail)?;
    let _ = events::append(
        &workspace,
        &session_id,
        events::Event::new(events::Kind::ModelReply, "voice", &reply.transcript).by_model(&model),
    );
    let _ = cascade_cli::stats::record(
        &workspace,
        &cascade_cli::stats::Usage {
            at: chrono::Utc::now(),
            model: model.clone(),
            mode,
            input_tokens: 0,
            output_tokens: cascade_cli::context::tokens(&reply.transcript) as u64,
            seconds: started.elapsed().as_secs_f64(),
            ok: true,
            images: 0,
            tools: 0,
        },
    );
    Ok(NativeVoice {
        session: updated,
        transcript: reply.transcript,
        audio: cascade_cli::api::base64(&reply.audio),
        media_type: reply.media_type,
    })
}

#[cfg(test)]
mod compaction_tests {
    use super::*;

    #[test]
    fn long_talk_keeps_its_start_and_end() {
        let mut older = vec![session::Message::new("user", "GOAL: build the thing")];
        older.extend((0..200).map(|i| session::Message::new("assistant", format!("step {i} {}", "x".repeat(500)))));
        older.push(session::Message::new("user", "LAST: ship it"));
        let text = fit_transcript(&older, 20_000);
        assert!(text.chars().count() < 21_000);
        assert!(text.contains("GOAL: build the thing") && text.contains("LAST: ship it"));
    }

    #[test]
    fn kept_turns_start_at_a_shown_message() {
        let messages = vec![
            session::Message::new("user", "a"),
            session::Message::new("tool", "t"),
            session::Message::new("assistant", "b"),
            session::Message::new("user", "c"),
        ];
        assert_eq!(start_of_last_shown(&messages, 2), 2);
        assert_eq!(start_of_last_shown(&messages, 3), 0);
    }
}
