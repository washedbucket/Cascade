//! The Agent Client Protocol (ACP): `cascade acp` speaks JSON-RPC 2.0 over stdin and stdout, one message per line, so
//! editors that host ACP agents (Zed and others) can run Cascade's agent in their own panel. Prompts run through the
//! same turn as the app (tools, memory, the work tools of code mode, the network policy and the firewall); replies
//! stream back as `session/update` notifications and web requests that need approval become
//! `session/request_permission` requests to the editor.

use crate::session::Message;
use crate::tools::agent::{Step, Stream, Turn};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

pub const PROTOCOL_VERSION: u64 = 1;
/// Longest line read from the editor; a bigger message is refused rather than buffered without limit.
const MAX_LINE: usize = 16 * 1024 * 1024;

struct Session {
    workspace: PathBuf,
    history: Vec<Message>,
    cancel: Option<Arc<AtomicBool>>,
}

#[derive(Clone)]
struct Peer {
    out: mpsc::UnboundedSender<Value>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>,
    next: Arc<AtomicU64>,
}

impl Peer {
    fn send(&self, message: Value) {
        let _ = self.out.send(message);
    }

    fn notify(&self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    fn update(&self, session: &str, update: Value) {
        self.notify("session/update", json!({ "sessionId": session, "update": update }));
    }

    /// A request to the editor; resolves with its result, or `None` when it answered with an error or went away.
    async fn request(&self, method: &str, params: Value) -> Option<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(id, tx);
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let reply = rx.await.ok()?;
        reply.get("result").cloned()
    }
}

type Sessions = Arc<Mutex<HashMap<String, Session>>>;

/// Serves ACP on stdin and stdout until the editor closes stdin. `home` is the workspace whose models and providers
/// answer when a session's folder has no Cascade setup of its own.
pub async fn serve(home: &Path) -> Result<()> {
    let home = home.canonicalize().unwrap_or_else(|_| home.to_path_buf());
    let (out, mut outgoing) = mpsc::unbounded_channel::<Value>();
    let writer = tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(message) = outgoing.recv().await {
            let mut line = message.to_string();
            line.push('\n');
            if stdout.write_all(line.as_bytes()).await.is_err() || stdout.flush().await.is_err() {
                break;
            }
        }
    });
    let peer = Peer { out, pending: Arc::new(Mutex::new(HashMap::new())), next: Arc::new(AtomicU64::new(1)) };
    let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await.context("reading from the editor")? {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.len() > MAX_LINE {
            peer.send(error(Value::Null, -32600, "message too large"));
            continue;
        }
        let message: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                peer.send(error(Value::Null, -32700, &format!("not JSON: {e}")));
                continue;
            }
        };
        let id = message.get("id").cloned();
        let Some(method) = message.get("method").and_then(Value::as_str).map(str::to_string) else {
            // A response to one of our requests.
            if let Some(id) = id.as_ref().and_then(Value::as_u64)
                && let Some(waiter) = peer.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id)
            {
                let _ = waiter.send(message);
            }
            continue;
        };
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let (peer, sessions, home) = (peer.clone(), sessions.clone(), home.clone());
        tokio::spawn(async move {
            let result = handle(&peer, &sessions, &home, &method, params).await;
            if let Some(id) = id {
                peer.send(match result {
                    Ok(value) => json!({ "jsonrpc": "2.0", "id": id, "result": value }),
                    Err(e) => error(
                        id,
                        if format!("{e}").starts_with("unknown method") { -32601 } else { -32603 },
                        &format!("{e:#}"),
                    ),
                });
            }
        });
    }
    drop(peer);
    let _ = writer.await;
    Ok(())
}

fn new_id(prefix: &str) -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{prefix}_{nanos:x}{:x}", SEQ.fetch_add(1, Ordering::Relaxed))
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

async fn handle(peer: &Peer, sessions: &Sessions, home: &Path, method: &str, params: Value) -> Result<Value> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "agentCapabilities": { "loadSession": false, "promptCapabilities": { "image": false, "audio": false, "embeddedContext": true } },
            "authMethods": [],
            "agentInfo": { "name": "cascade", "title": "Cascade", "version": env!("CARGO_PKG_VERSION") },
        })),
        "authenticate" => Ok(json!({})),
        "session/new" => {
            let cwd = params.get("cwd").and_then(Value::as_str).map(PathBuf::from);
            let workspace = workspace_for(home, cwd.as_deref());
            let id = new_id("sess");
            sessions
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.clone(), Session { workspace, history: Vec::new(), cancel: None });
            Ok(json!({ "sessionId": id }))
        }
        "session/cancel" => {
            let id = params.get("sessionId").and_then(Value::as_str).unwrap_or_default();
            if let Some(flag) =
                sessions.lock().unwrap_or_else(|e| e.into_inner()).get(id).and_then(|s| s.cancel.clone())
            {
                flag.store(true, Ordering::SeqCst);
            }
            Ok(Value::Null)
        }
        "session/prompt" => prompt(peer, sessions, params).await,
        other => anyhow::bail!("unknown method {other}"),
    }
}

/// The folder the editor opened when it has its own Cascade setup, or else `home`, whose models answer.
fn workspace_for(home: &Path, cwd: Option<&Path>) -> PathBuf {
    match cwd.and_then(|c| c.canonicalize().ok()) {
        Some(cwd) if cwd.join(".cascade").join("providers.toml").is_file() || cwd == home => cwd,
        _ => home.to_path_buf(),
    }
}

/// The prompt's content blocks as one message: text as it is, embedded files and links as context around it.
fn prompt_text(blocks: &[Value]) -> String {
    let mut out = String::new();
    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => out.push_str(block.get("text").and_then(Value::as_str).unwrap_or_default()),
            Some("resource") => {
                let resource = block.get("resource").cloned().unwrap_or(Value::Null);
                let uri = resource.get("uri").and_then(Value::as_str).unwrap_or("file");
                if let Some(text) = resource.get("text").and_then(Value::as_str) {
                    out.push_str(&format!("\n\n<file uri=\"{uri}\">\n{text}\n</file>\n"));
                }
            }
            Some("resource_link") => {
                let uri = block.get("uri").and_then(Value::as_str).unwrap_or_default();
                out.push_str(&format!("\n[{}]({uri})\n", block.get("name").and_then(Value::as_str).unwrap_or(uri)));
            }
            _ => {}
        }
        out.push('\n');
    }
    out.trim().to_string()
}

/// Splits streamed text into the answer and the model's `<think>` reasoning, across chunk boundaries.
#[derive(Default)]
pub(crate) struct Splitter {
    thinking: bool,
    held: String,
}

impl Splitter {
    pub(crate) fn push(&mut self, text: &str) -> Vec<(bool, String)> {
        self.held.push_str(text);
        let mut out = Vec::new();
        loop {
            let tag = if self.thinking { "</think>" } else { "<think>" };
            if let Some(at) = self.held.find(tag) {
                let before: String = self.held.drain(..at).collect();
                self.held.drain(..tag.len());
                if !before.is_empty() {
                    out.push((self.thinking, before));
                }
                self.thinking = !self.thinking;
                continue;
            }
            // Keep a tail that may be the start of a tag split over two chunks.
            let keep = (1..tag.len())
                .rev()
                .find(|n| {
                    self.held.len() >= *n
                        && self.held.is_char_boundary(self.held.len() - n)
                        && tag.starts_with(&self.held[self.held.len() - n..])
                })
                .unwrap_or(0);
            let ready: String = self.held.drain(..self.held.len() - keep).collect();
            if !ready.is_empty() {
                out.push((self.thinking, ready));
            }
            return out;
        }
    }
}

async fn prompt(peer: &Peer, sessions: &Sessions, params: Value) -> Result<Value> {
    let id = params.get("sessionId").and_then(Value::as_str).context("sessionId is missing")?.to_string();
    let blocks = params.get("prompt").and_then(Value::as_array).cloned().unwrap_or_default();
    let text = prompt_text(&blocks);
    anyhow::ensure!(!text.is_empty(), "the prompt is empty");
    let (workspace, history) = {
        let map = sessions.lock().unwrap_or_else(|e| e.into_inner());
        let session = map.get(&id).context("unknown session")?;
        (session.workspace.clone(), session.history.clone())
    };
    let reference = crate::model::adapter::default_reference(&workspace)
        .context("no model is set up; pick one in Cascade first")?;
    let (backend, _) = crate::model::adapter::resolve(&workspace, &reference, false, crate::config::Effort::Medium)?;
    let instructions = crate::skills::system_instructions(&workspace, "code")?;
    let mut turn = Turn::with_backend(&workspace, backend, true, &instructions, history, &text)?;
    turn.enable_memory();
    turn.enable_work();
    turn.set_session(&id);
    let cancel = turn.cancel_handle();
    if let Some(session) = sessions.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&id) {
        session.cancel = Some(cancel.clone());
    }
    let listener_peer = peer.clone();
    let listener_id = id.clone();
    let splitter = Arc::new(Mutex::new(Splitter::default()));
    turn.listen(Arc::new(move |event| match event {
        Stream::Text(chunk) => {
            for (thought, piece) in splitter.lock().unwrap_or_else(|e| e.into_inner()).push(&chunk) {
                let kind = if thought { "agent_thought_chunk" } else { "agent_message_chunk" };
                listener_peer.update(
                    &listener_id,
                    json!({ "sessionUpdate": kind, "content": { "type": "text", "text": piece } }),
                );
            }
        }
        Stream::Tasks(items) => {
            let entries: Vec<Value> = items
                .iter()
                .map(|t| {
                    let status = match t.status.as_str() {
                        "done" | "completed" => "completed",
                        "doing" | "in_progress" | "active" => "in_progress",
                        _ => "pending",
                    };
                    json!({ "content": t.text, "priority": "medium", "status": status })
                })
                .collect();
            listener_peer.update(&listener_id, json!({ "sessionUpdate": "plan", "entries": entries }));
        }
        Stream::Round | Stream::Background(_) | Stream::Results(_) => {}
    }));

    let mut step = turn.advance().await;
    let reply = loop {
        match step {
            Ok(Step::Reply(reply)) => break reply,
            Ok(Step::Paused(pause)) => break pause.message(),
            Ok(Step::Approval(requests)) => {
                let title = requests
                    .iter()
                    .map(|r| format!("{} {}", r.tool, r.outgoing.join(" ")))
                    .collect::<Vec<_>>()
                    .join("; ");
                let reason = requests.iter().map(|r| r.reason.clone()).collect::<Vec<_>>().join("; ");
                let call_id = new_id("call");
                let answer = peer.request("session/request_permission", json!({
                    "sessionId": id,
                    "toolCall": { "toolCallId": call_id, "title": title, "kind": "fetch", "status": "pending", "rawInput": { "reason": reason } },
                    "options": [
                        { "optionId": "allow", "name": "Allow", "kind": "allow_once" },
                        { "optionId": "reject", "name": "Decline", "kind": "reject_once" },
                    ],
                })).await;
                let allow = answer.as_ref().and_then(|a| a.pointer("/outcome/optionId")).and_then(Value::as_str)
                    == Some("allow");
                step = turn.answer(allow).await;
            }
            Err(e) if cancel.load(Ordering::SeqCst) => {
                let _ = e;
                break String::new();
            }
            Err(e) => return Err(e),
        }
    };
    let cancelled = cancel.load(Ordering::SeqCst);
    if let Some(session) = sessions.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&id) {
        session.cancel = None;
        session.history.push(Message::new("user", text));
        if !reply.is_empty() {
            session.history.push(Message::new("assistant", reply));
        }
    }
    Ok(json!({ "stopReason": if cancelled { "cancelled" } else { "end_turn" } }))
}
