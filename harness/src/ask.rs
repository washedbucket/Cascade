//! `cascade chat -q "..."`: one turn without the interface, for scripts and quick questions. The answer streams to
//! stdout as it is written; the model's reasoning is left out and each tool it calls shows on stderr, so
//! `cascade chat -q "..." > answer.md` keeps only the answer. Approvals are declined unless `--yes` is given. The
//! exchange is saved as a chat, so `--resume <id>` or `-c` (the latest chat) carries on from it, here or in the
//! interface. Ctrl-C stops the turn.

use crate::session::Message;
use crate::tools::agent::{Step, Stream, Turn};
use anyhow::{Context, Result, bail};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

/// The chat to carry on: an id, or the latest one with `latest`.
pub fn pick(workspace: &Path, resume: Option<String>, latest: bool) -> Result<Option<String>> {
    if resume.is_some() {
        return Ok(resume);
    }
    if !latest {
        return Ok(None);
    }
    let chats = crate::session::list(workspace)?;
    Ok(chats.iter().filter(|c| !c.archived && !c.temporary).max_by_key(|c| c.updated_at).map(|c| c.id.clone()))
}

/// Text on its way to stdout, a line at a time so tool-call lines can go to stderr instead.
#[derive(Default)]
struct Printer {
    line: String,
    /// Blank lines before the first words (left by the hidden reasoning) are dropped.
    started: bool,
}

impl Printer {
    fn push(&mut self, text: &str) {
        for ch in text.chars() {
            if !self.started && ch.is_whitespace() {
                continue;
            }
            self.started = true;
            self.line.push(ch);
            if ch == '\n' {
                self.flush_line();
            }
        }
        // Plain text shows as it comes; a line that may be a tool call waits until it is complete.
        if !self.line.trim_start().starts_with('<') && !self.line.is_empty() {
            print!("{}", self.line);
            let _ = std::io::stdout().flush();
            self.line.clear();
        }
    }

    fn flush_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        match line.trim_start().strip_prefix("<tool name=\"").and_then(|rest| rest.split('"').next()) {
            Some(tool) => eprintln!("  ⚙ {tool}"),
            None => {
                print!("{line}");
                let _ = std::io::stdout().flush();
            }
        }
    }
}

/// With `json`, stdout carries JSON lines instead of plain text: `text` pieces, `approval` requests and a final `done`.
pub async fn run(workspace: &Path, prompt: &str, resume: Option<String>, yes: bool, json: bool) -> Result<()> {
    let prompt = prompt.trim();
    if prompt.is_empty() {
        bail!("give the question after -q");
    }
    let config = crate::config::load(workspace)?;
    let mut session = match &resume {
        Some(id) => crate::session::load(workspace, id).with_context(|| format!("there is no chat {id}"))?,
        None => crate::session::new("New chat", None, config.mode.clone()),
    };
    let mode = session.mode.clone();
    // The model the app would use: a connected provider or a model on this computer.
    let reference = crate::model::adapter::default_reference(workspace)
        .context("no model is set up; pick one in Cascade or with cascade model")?;
    let (backend, _) = crate::model::adapter::resolve(workspace, &reference, false, crate::config::Effort::Medium)?;
    let instructions = crate::skills::system_instructions(workspace, &mode)?;
    let mut turn = Turn::with_backend(workspace, backend, true, &instructions, session.messages.clone(), prompt)?;
    turn.enable_memory();
    if matches!(mode.as_str(), "code" | "cowork") {
        turn.enable_work();
    }
    turn.set_session(&session.id);
    let cancel = turn.cancel_handle();
    let stopper = {
        let cancel = cancel.clone();
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                cancel.store(true, Ordering::SeqCst);
            }
        })
    };
    let printer = Arc::new(Mutex::new(Printer::default()));
    let splitter = Arc::new(Mutex::new(crate::acp::Splitter::default()));
    {
        let printer = printer.clone();
        turn.listen(Arc::new(move |event| match event {
            Stream::Text(chunk) => {
                for (thought, piece) in splitter.lock().unwrap_or_else(|e| e.into_inner()).push(&chunk) {
                    if thought {
                        continue;
                    }
                    if json {
                        println!("{}", serde_json::json!({"type": "text", "text": piece}));
                    } else {
                        printer.lock().unwrap_or_else(|e| e.into_inner()).push(&piece);
                    }
                }
            }
            Stream::Round if !json => {
                printer.lock().unwrap_or_else(|e| e.into_inner()).push("\n");
            }
            _ => {}
        }));
    }
    let mut step = turn.advance().await;
    let reply = loop {
        match step {
            Ok(Step::Reply(text)) => break crate::tools::agent::take_thinking(&text).1,
            Ok(Step::Paused(pause)) => break pause.message(),
            Ok(Step::Approval(requests)) => {
                for r in &requests {
                    if json {
                        println!(
                            "{}",
                            serde_json::json!({"type": "approval", "tool": r.tool.to_string(), "command": r.outgoing.join(" "), "reason": r.reason.to_string(), "allowed": yes})
                        );
                    } else {
                        eprintln!(
                            "  {} {} {} ({})",
                            if yes { "allowed:" } else { "declined:" },
                            r.tool,
                            r.outgoing.join(" "),
                            r.reason
                        );
                    }
                }
                if !yes && !json {
                    eprintln!("  run with --yes to allow these");
                }
                step = turn.answer(yes).await;
            }
            Err(_) if cancel.load(Ordering::SeqCst) => break String::new(),
            Err(error) => {
                stopper.abort();
                return Err(error);
            }
        }
    };
    stopper.abort();
    let stopped = cancel.load(Ordering::SeqCst);
    if json {
        println!("{}", serde_json::json!({"type": "done", "chat": session.id, "stopped": stopped, "answer": reply}));
    } else {
        printer.lock().unwrap_or_else(|e| e.into_inner()).flush_line();
        println!();
    }
    session.messages.push(Message::new("user", prompt.to_string()));
    if !reply.trim().is_empty() {
        let mut answer = Message::new("assistant", if stopped { format!("{reply}\n\n(stopped)") } else { reply });
        answer.used = turn.used();
        session.messages.push(answer);
    }
    session.updated_at = chrono::Utc::now();
    crate::session::retitle_if_default(&mut session);
    crate::session::save(workspace, &session)?;
    eprintln!("{}chat {} · cascade chat -c to continue", if stopped { "stopped · " } else { "" }, session.id);
    Ok(())
}
