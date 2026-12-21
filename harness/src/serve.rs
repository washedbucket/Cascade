//! `cascade serve`: a local HTTP API so other programs can drive Cascade's chats. Routes (all need
//! `Authorization: Bearer <token>`; the token is printed at start and kept in `.cascade/serve.token`):
//!
//! - `GET  /v1/sessions` lists chats.
//! - `POST /v1/sessions` creates a chat and returns it.
//! - `GET  /v1/sessions/{id}` returns one chat.
//! - `POST /v1/sessions/{id}/messages` with `{"text": "..."}` starts a turn in the background (409 while one runs).
//! - `GET  /v1/sessions/{id}/events?from={seq}` streams the chat's event log as server-sent events, from `seq` on.
//!
//! It listens on 127.0.0.1 only. Approval requests are declined: the API has no way to answer them yet.
//! Current limit: one request per connection, no TLS, no keep-alive; add them when a client needs them.

use crate::session::events::{self, Event, Kind};
use crate::tools::agent::{Step, Turn};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

pub const DEFAULT_PORT: u16 = 8787;
const MAX_BODY: usize = 64 * 1024;
const STREAM_SECONDS: u64 = 30 * 60;
const TOKEN_FILE: &str = "serve.token";

struct State {
    workspace: PathBuf,
    token: String,
    busy: Mutex<HashSet<String>>,
}

struct Request {
    method: String,
    path: String,
    query: String,
    authorized: bool,
    body: Vec<u8>,
}

#[derive(Deserialize)]
struct NewMessage {
    text: String,
}

/// Starts the API on `127.0.0.1:port` and serves until the process stops.
pub async fn run(workspace: PathBuf, port: u16) -> Result<()> {
    let token = crate::session::new_id();
    let path = workspace.join(".cascade").join(TOKEN_FILE);
    std::fs::create_dir_all(path.parent().unwrap_or(&workspace))?;
    crate::config::write_atomic(&path, token.as_bytes())?;
    let listener =
        TcpListener::bind(("127.0.0.1", port)).await.with_context(|| format!("cannot listen on 127.0.0.1:{port}"))?;
    println!(
        "Cascade API on http://127.0.0.1:{port}/v1 · token in .cascade/{TOKEN_FILE} · send it as Authorization: Bearer <token>"
    );
    let state = Arc::new(State { workspace, token, busy: Mutex::new(HashSet::new()) });
    loop {
        let (stream, _) = listener.accept().await?;
        let state = state.clone();
        tokio::spawn(async move {
            let _ = connection(state, stream).await;
        });
    }
}

async fn connection(state: Arc<State>, stream: TcpStream) -> Result<()> {
    let mut reader = BufReader::new(stream);
    let request = read_request(&mut reader, &state.token).await?;
    let mut stream = reader.into_inner();
    if !request.authorized {
        return respond(&mut stream, 401, json!({"error": "a valid Authorization: Bearer token is needed"})).await;
    }
    let parts: Vec<&str> = request.path.trim_matches('/').split('/').collect();
    match (request.method.as_str(), parts.as_slice()) {
        ("GET", ["v1", "sessions"]) => {
            let chats = crate::session::list(&state.workspace)?;
            respond(&mut stream, 200, serde_json::to_value(&chats)?).await
        }
        ("POST", ["v1", "sessions"]) => {
            let session = crate::session::new("New chat", None, "chat");
            crate::session::save(&state.workspace, &session)?;
            respond(&mut stream, 201, serde_json::to_value(&session)?).await
        }
        ("GET", ["v1", "sessions", id]) => match crate::session::load(&state.workspace, id) {
            Ok(session) => respond(&mut stream, 200, serde_json::to_value(&session)?).await,
            Err(_) => respond(&mut stream, 404, json!({"error": "no such chat"})).await,
        },
        ("POST", ["v1", "sessions", id, "messages"]) => {
            let Ok(message) = serde_json::from_slice::<NewMessage>(&request.body) else {
                return respond(&mut stream, 400, json!({"error": "the body must be {\"text\": \"...\"}"})).await;
            };
            if message.text.trim().is_empty() || crate::session::load(&state.workspace, id).is_err() {
                return respond(&mut stream, 400, json!({"error": "no such chat, or the text is empty"})).await;
            }
            if !state.busy.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string()) {
                return respond(&mut stream, 409, json!({"error": "this chat already has a turn running"})).await;
            }
            let (worker, id_owned) = (state.clone(), id.to_string());
            tokio::spawn(async move {
                if let Err(error) = turn(&worker.workspace, &id_owned, &message.text).await {
                    let _ = events::append(
                        &worker.workspace,
                        &id_owned,
                        Event::new(Kind::Error, "cascade", format!("{error:#}")),
                    );
                }
                worker.busy.lock().unwrap_or_else(|e| e.into_inner()).remove(&id_owned);
            });
            respond(&mut stream, 202, json!({"status": "started"})).await
        }
        ("GET", ["v1", "sessions", id, "events"]) => {
            if crate::session::load(&state.workspace, id).is_err() {
                return respond(&mut stream, 404, json!({"error": "no such chat"})).await;
            }
            let from = query_value(&request.query, "from").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            stream_events(&mut stream, &state.workspace, id, from).await
        }
        _ => respond(&mut stream, 404, json!({"error": "no such route"})).await,
    }
}

/// One turn of a chat: the message is saved, the model answers with the chat's history, and the answer is saved and logged.
async fn turn(workspace: &Path, id: &str, text: &str) -> Result<()> {
    let mut session = crate::session::load(workspace, id)?;
    let reference = crate::model::adapter::default_reference(workspace)
        .context("no model is set up; pick one in Cascade or with cascade model")?;
    let (backend, _) = crate::model::adapter::resolve(workspace, &reference, false, crate::config::Effort::Medium)?;
    let instructions = crate::skills::system_instructions(workspace, &session.mode)?;
    let history = session.messages.clone();
    let mut turn = Turn::with_backend(workspace, backend, true, &instructions, history, text)?;
    turn.enable_memory();
    if matches!(session.mode.as_str(), "code" | "cowork") {
        turn.enable_work();
    }
    turn.set_session(id);
    let _ = events::append(workspace, id, Event::new(Kind::UserMessage, "api", text));
    let reply;
    let mut step = turn.advance().await;
    loop {
        match step? {
            Step::Reply(answer) => {
                reply = crate::tools::agent::take_thinking(&answer).1;
                break;
            }
            Step::Paused(pause) => {
                reply = pause.message();
                break;
            }
            Step::Approval(requests) => {
                for request in &requests {
                    let _ = events::append(
                        workspace,
                        id,
                        Event::new(Kind::Approval, request.tool, format!("declined: {}", request.outgoing.join(" "))),
                    );
                }
                step = turn.answer(false).await;
            }
        }
    }
    session.messages.push(crate::session::Message::new("user", text.to_string()));
    session.messages.push(crate::session::Message::new("assistant", reply.clone()));
    session.updated_at = chrono::Utc::now();
    crate::session::save(workspace, &session)?;
    let _ = events::append(workspace, id, Event::new(Kind::ModelReply, reference, reply));
    Ok(())
}

async fn stream_events(stream: &mut TcpStream, workspace: &Path, id: &str, mut from: u64) -> Result<()> {
    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n").await?;
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_secs(STREAM_SECONDS) {
        let batch = events::read(workspace, id, from, 100)?;
        for event in &batch {
            let data = serde_json::to_string(event)?;
            stream
                .write_all(format!("id: {}\nevent: {}\ndata: {data}\n\n", event.seq, event.kind.label()).as_bytes())
                .await?;
            from = event.seq + 1;
        }
        stream.flush().await?;
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Ok(())
}

async fn read_request(reader: &mut BufReader<TcpStream>, token: &str) -> Result<Request> {
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    let mut words = line.split_whitespace();
    let method = words.next().unwrap_or("").to_string();
    let target = words.next().unwrap_or("/").to_string();
    let (path, query) =
        target.split_once('?').map(|(p, q)| (p.to_string(), q.to_string())).unwrap_or((target.clone(), String::new()));
    let mut length = 0usize;
    let mut authorized = false;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).await? == 0 {
            break;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            match name.trim().to_ascii_lowercase().as_str() {
                "content-length" => length = value.trim().parse().unwrap_or(0),
                "authorization" => {
                    authorized = value.trim().strip_prefix("Bearer ").is_some_and(|given| same(given.trim(), token))
                }
                _ => {}
            }
        }
    }
    if length > MAX_BODY {
        bail!("the request body is larger than {MAX_BODY} bytes");
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).await?;
    Ok(Request { method, path, query, authorized, body })
}

/// Compares two secrets without stopping at the first different byte.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| pair.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v.to_string()))
}

async fn respond(stream: &mut TcpStream, status: u16, body: Value) -> Result<()> {
    let text = serde_json::to_string(&body)?;
    let reason = match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        409 => "Conflict",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        text.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(text.as_bytes()).await?;
    stream.flush().await?;
    Ok(())
}
