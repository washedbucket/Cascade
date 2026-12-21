//! Voice conversations: speech from the microphone streamed to transcription, spoken replies, and interrupting the
//! assistant by talking.

use cascade_cli::{api, config, session, voice};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::{Notify, mpsc};

pub const VOICE_EVENT: &str = "cascade://voice";
const AHEAD: u64 = 3;
const LINGER: Duration = Duration::from_secs(600);
const MARK: &str = " …";

#[derive(Debug, Clone, Serialize)]
pub struct VoiceEvent {
    pub stream: String,
    pub seq: u64,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_type: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

enum Job {
    Say(voice::Piece),
    End,
}

pub struct Stream {
    pub id: String,
    turn: Option<String>,
    session: String,
    workspace: PathBuf,
    segmenter: Mutex<voice::Segmenter>,
    jobs: mpsc::UnboundedSender<Job>,
    stopped: AtomicBool,
    played: AtomicU64,
    wake: Notify,
    heard: Mutex<Vec<usize>>,
}

enum Settle {
    Pending(usize),
    Done { raw: String, saved: String },
}

static STREAMS: Mutex<Option<HashMap<String, Arc<Stream>>>> = Mutex::new(None);
static TURNS: Mutex<Option<HashMap<String, Settle>>> = Mutex::new(None);

fn streams() -> std::sync::MutexGuard<'static, Option<HashMap<String, Arc<Stream>>>> {
    STREAMS.lock().unwrap_or_else(|e| e.into_inner())
}

fn turns() -> std::sync::MutexGuard<'static, Option<HashMap<String, Settle>>> {
    TURNS.lock().unwrap_or_else(|e| e.into_inner())
}

fn event(stream: &str, seq: u64, kind: &'static str) -> VoiceEvent {
    VoiceEvent { stream: stream.to_string(), seq, kind, media_type: None, data: None, text: None, error: None }
}

impl Stream {
    pub fn feed(&self, delta: &str) {
        if self.stopped.load(Ordering::Relaxed) {
            return;
        }
        let pieces = self.segmenter.lock().unwrap_or_else(|e| e.into_inner()).push(delta);
        for piece in pieces {
            let _ = self.jobs.send(Job::Say(piece));
        }
    }

    pub fn reset(&self) {
        self.segmenter.lock().unwrap_or_else(|e| e.into_inner()).reset();
    }

    pub fn finish(&self) {
        let pieces = self.segmenter.lock().unwrap_or_else(|e| e.into_inner()).finish();
        for piece in pieces {
            let _ = self.jobs.send(Job::Say(piece));
        }
        let _ = self.jobs.send(Job::End);
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        self.wake.notify_waiters();
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    async fn until(&self, ready: impl Fn(&Self) -> bool) {
        loop {
            let notified = self.wake.notified();
            if self.stopped() || ready(self) {
                return;
            }
            notified.await;
        }
    }
}

pub fn start(app: &AppHandle, workspace: PathBuf, session_id: &str, turn: Option<&str>) -> Result<Arc<Stream>, String> {
    let settings = voice::check_speech(&workspace).map_err(|e| format!("{e:#}"))?;
    let (jobs, rx) = mpsc::unbounded_channel();
    let stream = Arc::new(Stream {
        id: crate::turns::random_id()?,
        turn: turn.map(str::to_string),
        session: session_id.to_string(),
        workspace,
        segmenter: Mutex::new(voice::Segmenter::new()),
        jobs,
        stopped: AtomicBool::new(false),
        played: AtomicU64::new(0),
        wake: Notify::new(),
        heard: Mutex::new(Vec::new()),
    });
    streams().get_or_insert_with(HashMap::new).insert(stream.id.clone(), stream.clone());
    tauri::async_runtime::spawn(work(app.clone(), settings, stream.clone(), rx));
    Ok(stream)
}

async fn work(app: AppHandle, settings: voice::Settings, stream: Arc<Stream>, mut rx: mpsc::UnboundedReceiver<Job>) {
    let scanner = cascade_cli::security::leak::Scanner::for_workspace(&stream.workspace);
    let mut seq = 0u64;
    let mut ended = false;
    while let Some(job) = rx.recv().await {
        if stream.stopped() {
            break;
        }
        match job {
            Job::Say(piece) => {
                stream.until(|s| seq < s.played.load(Ordering::Relaxed) + AHEAD).await;
                if stream.stopped() {
                    break;
                }
                let text = scanner.redact(&piece.text).0;
                match voice::synthesize(&stream.workspace, &settings, &text).await {
                    Ok(audio) => {
                        stream.heard.lock().unwrap_or_else(|e| e.into_inner()).push(piece.raw_end);
                        if stream.stopped() {
                            break;
                        }
                        let mut payload = event(&stream.id, seq, "audio");
                        payload.media_type = Some(audio.media_type);
                        payload.data = Some(api::base64(&audio.data));
                        payload.text = Some(text);
                        let _ = app.emit(VOICE_EVENT, payload);
                        seq += 1;
                    }
                    Err(error) => {
                        let mut payload = event(&stream.id, seq, "error");
                        payload.error = Some(format!("{error:#}"));
                        let _ = app.emit(VOICE_EVENT, payload);
                        stream.stop();
                        break;
                    }
                }
            }
            Job::End => {
                ended = true;
                let _ = app.emit(VOICE_EVENT, event(&stream.id, seq, "end"));
                break;
            }
        }
    }
    if ended {
        let _ = tokio::time::timeout(LINGER, stream.until(|s| s.played.load(Ordering::Relaxed) >= seq)).await;
    } else {
        let _ = app.emit(VOICE_EVENT, event(&stream.id, seq, "stopped"));
    }
    forget(&stream);
}

fn forget(stream: &Stream) {
    if let Some(map) = streams().as_mut() {
        map.remove(&stream.id);
    }
    if let Some(turn) = &stream.turn
        && let Some(map) = turns().as_mut()
        && matches!(map.get(turn), Some(Settle::Done { .. }))
    {
        map.remove(turn);
    }
}

fn find(id: &str) -> Result<Arc<Stream>, String> {
    streams().as_ref().and_then(|m| m.get(id).cloned()).ok_or_else(|| "that voice stream has ended".to_string())
}

pub fn for_turn(turn: &str) -> Option<Arc<Stream>> {
    streams().as_ref().and_then(|m| m.values().find(|s| s.turn.as_deref() == Some(turn)).cloned())
}

fn marked(text: &str) -> String {
    if text.is_empty() { MARK.trim().to_string() } else { format!("{text}{MARK}") }
}

pub fn settle(
    turn: &str,
    reply: &str,
    redact: impl Fn(&str) -> String,
    save: impl FnOnce(Option<String>) -> Option<String>,
) {
    let mut guard = turns();
    let map = guard.get_or_insert_with(HashMap::new);
    let cut = match map.remove(turn) {
        Some(Settle::Pending(end)) => Some(marked(&redact(&voice::cut_answer(reply, end)))),
        _ => None,
    };
    let interrupted = cut.is_some();
    let saved = save(cut);
    if !interrupted
        && let Some(saved) = saved
        && for_turn(turn).is_some()
    {
        map.insert(turn.to_string(), Settle::Done { raw: reply.to_string(), saved });
    }
}

pub fn discard(turn: &str) {
    if let Some(map) = turns().as_mut() {
        map.remove(turn);
    }
}

pub fn interrupt(stream_id: &str, heard: Option<u64>) -> Result<(), String> {
    let stream = find(stream_id)?;
    stream.stop();
    let end = heard
        .and_then(|seq| stream.heard.lock().unwrap_or_else(|e| e.into_inner()).get(seq as usize).copied())
        .unwrap_or(0);
    let Some(turn) = stream.turn.clone() else { return Ok(()) };
    let mut guard = turns();
    let map = guard.get_or_insert_with(HashMap::new);
    match map.remove(&turn) {
        Some(Settle::Done { raw, saved }) => {
            drop(guard);
            let safety = config::load(&stream.workspace).map(|c| c.safety).unwrap_or(true);
            let scanner = cascade_cli::security::leak::Scanner::for_workspace(&stream.workspace);
            let cut = voice::cut_answer(&raw, end);
            let kept = marked(&if safety { scanner.redact(&cut).0 } else { cut });
            session::update(&stream.workspace, &stream.session, |s| {
                if let Some(message) = s
                    .messages
                    .iter_mut()
                    .rev()
                    .find(|m| matches!(m.role.as_str(), "assistant" | "cascade") && m.content == saved)
                {
                    message.content = kept.clone();
                }
            })
            .map_err(|e| format!("{e:#}"))?;
        }
        _ => {
            map.insert(turn.clone(), Settle::Pending(end));
            drop(guard);
            crate::turns::cancel(&turn);
        }
    }
    Ok(())
}

pub fn played(stream_id: &str, seq: u64) {
    if let Ok(stream) = find(stream_id) {
        stream.played.fetch_max(seq + 1, Ordering::Relaxed);
        stream.wake.notify_waiters();
    }
}

pub fn stop(stream_id: &str) {
    if let Ok(stream) = find(stream_id) {
        stream.stop();
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn voice_read(app: AppHandle, session_id: String, shown: usize) -> Result<String, String> {
    let workspace = crate::turns::workspace().map_err(|e| format!("{e:#}"))?;
    let chat = session::load(&workspace, &session_id).map_err(|e| format!("{e:#}"))?;
    let index = session::shown_position(&chat, shown).ok_or("there is no message at that position")?;
    let text = chat.messages[index].content.clone();
    let stream = start(&app, workspace, &session_id, None)?;
    stream.feed(&text);
    stream.finish();
    Ok(stream.id.clone())
}

#[tauri::command(rename_all = "snake_case")]
pub fn voice_played(stream: String, seq: u64) {
    played(&stream, seq);
}

#[tauri::command(rename_all = "snake_case")]
pub fn voice_stop(stream: String) {
    stop(&stream);
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn voice_interrupt(stream: String, heard: Option<u64>) -> Result<(), String> {
    interrupt(&stream, heard)
}

/// lwlaf:begin
/// This module's commands on LwLaF, called the same way the frontend calls them through Tauri.
///
/// Note:
///
/// lwlaf:end
pub(crate) fn lwlaf_commands(builder: lwlaf::Builder) -> lwlaf::Builder {
    use crate::host;
    builder
        .command("voice_played", |args, _app| {
            voice_played(host::arg::<String>(&args, "stream")?, host::arg::<u64>(&args, "seq")?);
            Ok(serde_json::Value::Null)
        })
        .command("voice_stop", |args, _app| {
            voice_stop(host::arg::<String>(&args, "stream")?);
            Ok(serde_json::Value::Null)
        })
        .command("voice_interrupt", |args, _app| {
            host::reply(voice_interrupt(
                host::arg::<String>(&args, "stream")?,
                host::arg::<Option<u64>>(&args, "heard")?,
            ))
        })
}
