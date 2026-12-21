//! The CLI inside the TUI: a slash command such as `/brain query "retry policy"` runs `cascade brain query "retry policy"`
//! in the background and puts its output in the chat, so the TUI and the CLI share one implementation and cannot
//! drift apart. Commands that serve until stopped (`/serve`, `/fleet`, `/chat-api`, `/devtools`) stay running as jobs
//! (`/jobs`, `/stop <n>`). The arguments are split into words by this module and handed to the program directly, with no shell.

use anyhow::Result;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::process::Command;
use tokio::task::JoinHandle;

/// CLI groups that run once and print. Each is also a slash command.
pub const GROUPS: &[&str] = &[
    "status", "doctor", "model", "session", "vault", "index", "remote", "sandbox", "engine", "api", "skill", "flow",
    "vision", "image", "audio", "graph", "brain", "profile", "photos3d", "train", "agent", "run", "herd",
];
/// CLI commands that serve until stopped; they run as jobs.
pub const SERVERS: &[&str] = &["serve", "fleet", "chat-api", "devtools"];
/// CLI commands that need a terminal of their own (they talk over stdin and stdout, or take it over).
pub const TERMINAL_ONLY: &[&str] = &["start", "acp"];

/// The most output kept from one command, in characters.
const MAX_OUTPUT: usize = 20_000;
/// A one-off command that runs longer than this is stopped.
const MAX_SECONDS: u64 = 600;

pub struct Job {
    pub id: usize,
    pub label: String,
    pub server: bool,
    done: Arc<Mutex<Option<String>>>,
    handle: JoinHandle<()>,
}

impl Job {
    /// The command's output once it has finished.
    pub fn take(&self) -> Option<String> {
        self.done.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// Stops the command; the process is killed with it.
    pub fn stop(&self) {
        self.handle.abort();
    }
}

/// Runs `cascade --workspace <workspace> <args>` in the background.
pub fn spawn(workspace: &Path, id: usize, args: Vec<String>, server: bool) -> Result<Job> {
    let exe = std::env::current_exe()?;
    let label = args.join(" ");
    let done = Arc::new(Mutex::new(None));
    let slot = done.clone();
    let workspace = workspace.to_path_buf();
    let handle = tokio::spawn(async move {
        let mut command = Command::new(exe);
        command.arg("--workspace").arg(&workspace).args(&args).stdin(Stdio::null()).kill_on_drop(true);
        let run = command.output();
        let text = if server {
            render(run.await)
        } else {
            match tokio::time::timeout(Duration::from_secs(MAX_SECONDS), run).await {
                Ok(result) => render(result),
                Err(_) => format!("stopped after {MAX_SECONDS} seconds"),
            }
        };
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(text);
    });
    Ok(Job { id, label, server, done, handle })
}

fn render(result: std::io::Result<std::process::Output>) -> String {
    let output = match result {
        Ok(output) => output,
        Err(error) => return format!("cannot run: {error}"),
    };
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    let errors = String::from_utf8_lossy(&output.stderr);
    if !errors.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&errors);
    }
    let mut text = plain(&text);
    if text.chars().count() > MAX_OUTPUT {
        text = text.chars().take(MAX_OUTPUT).collect::<String>() + "\n… (cut)";
    }
    if text.trim().is_empty() {
        text = if output.status.success() { "done".into() } else { format!("failed ({})", output.status) };
    } else if !output.status.success() {
        text.push_str(&format!("\n({})", output.status));
    }
    text.trim_end().to_string()
}

/// The text without terminal color codes.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for n in chars.by_ref() {
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// Splits a command line into words; single or double quotes keep spaces inside a word.
pub fn words(text: &str) -> Vec<String> {
    let (mut out, mut word, mut quote, mut open) = (Vec::new(), String::new(), None::<char>, false);
    for c in text.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                open = true;
            }
            None if c.is_whitespace() => {
                if open || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                    open = false;
                }
            }
            None => word.push(c),
        }
    }
    if open || !word.is_empty() {
        out.push(word);
    }
    out
}
