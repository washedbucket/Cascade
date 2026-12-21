//! The herd: helper agents that work in the background on a task of their own (Cascade itself, or another coding agent)
//! while you or another agent keep going. Each helper says whether it is working, waiting for an answer, done or
//! failed; `send` steers it or answers its question; what it reports lands in its starter's reports, which the
//! assistant reads with `helper_wait` and the app shows on the Helpers page. A helper started from the `cascade`
//! command runs in its own process and keeps going after the terminal closes; one started in the desktop app runs
//! inside the app. Everything lives in `.cascade/herd/<id>/` as plain files.
//! Current limit: in-app helpers stop when the app quits (they show as stopped and a message starts them again); run them
//! through a detached `cascade herd worker` once the app ships the CLI beside itself.
//! Current limit: helpers started by an in-app Cascade helper report to the top level, not to that helper.

use crate::session::Message;
use crate::tools::agent::{Step, Stream, Turn};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

pub const AGENTS: &[&str] = &["cascade", "claude", "codex"];
pub const MAX_TASK_CHARS: usize = 20_000;
/// How long a helper with nothing to do waits for a message before its worker ends (a later message starts it again).
const IDLE: Duration = Duration::from_secs(30 * 60);
/// A worker that has not said it is alive for this long is gone.
const STALE_SECONDS: i64 = 30;
const REPORT_CHARS: usize = 8_000;
pub const ENV_ID: &str = "CASCADE_HERD_ID";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Helper {
    pub id: String,
    pub agent: String,
    pub task: String,
    #[serde(default)]
    pub parent: Option<String>,
    /// working, waiting, done, failed or stopped.
    pub status: String,
    pub created: i64,
    pub updated: i64,
    #[serde(default)]
    pub turns: u32,
    /// Messages of the inbox already taken.
    #[serde(default)]
    pub inbox_read: usize,
    /// Reports already handed to the starter by `wait`.
    #[serde(default)]
    pub delivered: usize,
    /// Whether a worker is running it now (not stored).
    #[serde(default, skip_deserializing)]
    pub alive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub at: i64,
    pub from: String,
    /// report (an answer), question (it waits for you), note (an update it sent), failed.
    pub kind: String,
    pub text: String,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn root(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("herd")
}

fn folder(workspace: &Path, id: &str) -> Result<PathBuf> {
    ensure!(
        !id.is_empty() && id.len() <= 16 && id.chars().all(|c| c.is_ascii_alphanumeric()),
        "{id} is not a helper id"
    );
    Ok(root(workspace).join(id))
}

pub fn load(workspace: &Path, id: &str) -> Result<Helper> {
    let dir = folder(workspace, id)?;
    let text = std::fs::read_to_string(dir.join("helper.json")).with_context(|| format!("there is no helper {id}"))?;
    let mut helper: Helper = serde_json::from_str(&text)?;
    let beat = std::fs::read_to_string(dir.join("alive")).ok().and_then(|s| s.trim().parse::<i64>().ok()).unwrap_or(0);
    helper.alive = now() - beat <= STALE_SECONDS;
    if !helper.alive && matches!(helper.status.as_str(), "working" | "waiting") {
        helper.status = "stopped".into();
    }
    Ok(helper)
}

fn save(workspace: &Path, helper: &Helper) -> Result<()> {
    let dir = folder(workspace, &helper.id)?;
    std::fs::create_dir_all(&dir)?;
    let temp = dir.join("helper.json.tmp");
    std::fs::write(&temp, serde_json::to_vec_pretty(helper)?)?;
    std::fs::rename(&temp, dir.join("helper.json"))?;
    Ok(())
}

fn change(workspace: &Path, id: &str, edit: impl FnOnce(&mut Helper)) -> Result<Helper> {
    let mut helper = load(workspace, id)?;
    edit(&mut helper);
    helper.updated = now();
    save(workspace, &helper)?;
    Ok(helper)
}

fn set_status(workspace: &Path, id: &str, status: &str) {
    let _ = change(workspace, id, |h| h.status = status.into());
}

/// Every helper of this workspace, newest first.
pub fn list(workspace: &Path) -> Vec<Helper> {
    let mut all: Vec<Helper> = std::fs::read_dir(root(workspace))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| load(workspace, &e.file_name().to_string_lossy()).ok())
        .collect();
    all.sort_by(|a, b| b.created.cmp(&a.created).then(b.id.cmp(&a.id)));
    all
}

pub fn reports(workspace: &Path, id: &str) -> Result<Vec<Report>> {
    let text = std::fs::read_to_string(folder(workspace, id)?.join("reports.jsonl")).unwrap_or_default();
    Ok(text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
}

fn append(path: &Path, line: &str) -> Result<()> {
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())?;
    Ok(())
}

pub fn report(workspace: &Path, id: &str, kind: &str, text: &str) -> Result<()> {
    let text: String = text.trim().chars().take(REPORT_CHARS).collect();
    let line = serde_json::to_string(&Report { at: now(), from: id.into(), kind: kind.into(), text })?;
    append(&folder(workspace, id)?.join("reports.jsonl"), &format!("{line}\n"))
}

/// What the helper printed or said so far, at most `max` characters from the end.
pub fn log(workspace: &Path, id: &str, max: usize) -> Result<String> {
    let text = std::fs::read_to_string(folder(workspace, id)?.join("log.txt")).unwrap_or_default();
    let skip = text.chars().count().saturating_sub(max);
    Ok(text.chars().skip(skip).collect())
}

fn log_line(workspace: &Path, id: &str, text: &str) {
    if let Ok(dir) = folder(workspace, id) {
        let _ = append(&dir.join("log.txt"), text);
    }
}

/// Starts a helper on `task` and returns it; it runs until the task is done and then waits for messages.
pub fn start(workspace: &Path, agent: &str, task: &str, parent: Option<String>) -> Result<Helper> {
    check(workspace, agent, task)?;
    std::fs::create_dir_all(root(workspace))?;
    let next =
        list(workspace).iter().filter_map(|h| h.id.strip_prefix('h')?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
    let helper = Helper {
        id: format!("h{next}"),
        agent: agent.into(),
        task: task.trim().into(),
        parent,
        status: "working".into(),
        created: now(),
        updated: now(),
        turns: 0,
        inbox_read: 0,
        delivered: 0,
        alive: true,
    };
    save(workspace, &helper)?;
    launch(workspace, &helper.id)?;
    Ok(helper)
}

pub fn check(_workspace: &Path, agent: &str, task: &str) -> Result<()> {
    ensure!(AGENTS.contains(&agent), "helpers are {}", AGENTS.join(", "));
    ensure!(
        !task.trim().is_empty() && task.chars().count() <= MAX_TASK_CHARS,
        "a helper needs a task of at most {MAX_TASK_CHARS} characters"
    );
    if agent != "cascade" {
        let found = crate::agents::find(agent)?;
        ensure!(
            crate::agents::locate(found.program).is_some(),
            "{} is not installed; install it with {}",
            found.name,
            found.install
        );
    }
    Ok(())
}

/// Steers a helper or answers its question; a helper whose worker ended starts again to read it.
pub fn send(workspace: &Path, id: &str, text: &str) -> Result<Helper> {
    ensure!(
        !text.trim().is_empty() && text.chars().count() <= MAX_TASK_CHARS,
        "a message is 1 to {MAX_TASK_CHARS} characters"
    );
    let helper = load(workspace, id)?;
    let line = serde_json::to_string(&serde_json::json!({ "at": now(), "text": text.trim() }))?;
    let dir = folder(workspace, id)?;
    let _ = std::fs::remove_file(dir.join("stop"));
    append(&dir.join("inbox.jsonl"), &format!("{line}\n"))?;
    log_line(workspace, id, &format!("\n> {}\n", text.trim()));
    if !helper.alive {
        launch(workspace, id)?;
    }
    load(workspace, id)
}

pub fn stop(workspace: &Path, id: &str) -> Result<Helper> {
    std::fs::write(folder(workspace, id)?.join("stop"), b"")?;
    change(workspace, id, |h| h.status = "stopped".into())
}

/// Forgets a helper that is not running.
pub fn remove(workspace: &Path, id: &str) -> Result<()> {
    let helper = load(workspace, id)?;
    ensure!(!helper.alive, "stop {id} first");
    std::fs::remove_dir_all(folder(workspace, id)?)?;
    Ok(())
}

/// Reports from the helpers `parent` started that it has not seen yet, waiting up to `seconds` for the first one.
/// Returns at once when none of those helpers is still running.
pub async fn wait(workspace: &Path, parent: Option<&str>, seconds: u64) -> Result<Vec<Report>> {
    let until = std::time::Instant::now() + Duration::from_secs(seconds);
    loop {
        let mine: Vec<Helper> = list(workspace).into_iter().filter(|h| h.parent.as_deref() == parent).collect();
        let mut fresh = Vec::new();
        for helper in &mine {
            let all = reports(workspace, &helper.id)?;
            if all.len() > helper.delivered {
                fresh.extend(all[helper.delivered..].iter().cloned());
                let count = all.len();
                change(workspace, &helper.id, |h| h.delivered = count)?;
            }
        }
        if !fresh.is_empty()
            || std::time::Instant::now() >= until
            || !mine.iter().any(|h| h.alive && h.status != "done")
        {
            fresh.sort_by_key(|r| r.at);
            return Ok(fresh);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// The reports as `<helper>` blocks for a model to read.
pub fn render(reports: &[Report]) -> String {
    if reports.is_empty() {
        return "No new reports from helpers.".into();
    }
    reports
        .iter()
        .map(|r| format!("<helper from=\"{}\" kind=\"{}\">\n{}\n</helper>", r.from, r.kind, r.text))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Runs the helper's worker: in its own detached process from the `cascade` command, inside this process otherwise.
fn launch(workspace: &Path, id: &str) -> Result<()> {
    let exe = std::env::current_exe()?;
    if exe.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("cascade")) {
        let mut command = std::process::Command::new(exe);
        command
            .arg("--workspace")
            .arg(workspace)
            .args(["herd", "worker", id])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use std::os::windows::process::CommandExt;
            use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
            // Windows hands every inheritable handle to the child, so a worker would hold the caller's output pipe
            // open and `id=$(cascade herd run ...)` would wait for it; this short-lived process stops sharing them.
            for handle in
                [std::io::stdin().as_raw_handle(), std::io::stdout().as_raw_handle(), std::io::stderr().as_raw_handle()]
            {
                // SAFETY: our own standard handles, valid for the life of the process; only the inherit flag changes.
                unsafe { SetHandleInformation(handle as _, HANDLE_FLAG_INHERIT, 0) };
            }
            // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP: no console, and Ctrl-C in the terminal does not reach it.
            command.creation_flags(0x0800_0000 | 0x0000_0200);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        command.spawn().context("could not start the helper")?;
    } else {
        let handle = tokio::runtime::Handle::try_current().context("helpers need a running runtime")?;
        handle.spawn(drive(workspace.to_path_buf(), id.to_string()));
    }
    beat(workspace, id);
    Ok(())
}

fn beat(workspace: &Path, id: &str) {
    if let Ok(dir) = folder(workspace, id) {
        let _ = std::fs::write(dir.join("alive"), now().to_string());
    }
}

fn stopped(workspace: &Path, id: &str) -> bool {
    folder(workspace, id).is_ok_and(|d| d.join("stop").exists())
}

/// The next unread inbox message, waiting up to `timeout`; `None` when it times out or the helper is stopped.
async fn next_message(workspace: &Path, id: &str, timeout: Duration) -> Option<String> {
    let until = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < until && !stopped(workspace, id) {
        let helper = load(workspace, id).ok()?;
        let inbox = std::fs::read_to_string(folder(workspace, id).ok()?.join("inbox.jsonl")).unwrap_or_default();
        if let Some(line) = inbox.lines().nth(helper.inbox_read) {
            let _ = change(workspace, id, |h| h.inbox_read += 1);
            if let Some(text) = serde_json::from_str::<serde_json::Value>(line)
                .ok()
                .and_then(|v| v.get("text")?.as_str().map(str::to_string))
            {
                return Some(text);
            }
            continue;
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
    None
}

/// The worker: does the task, reports, then takes messages until it is stopped or idle for a while.
pub async fn drive(workspace: PathBuf, id: String) {
    let ws = workspace.as_path();
    let heart = {
        let (ws, id) = (workspace.clone(), id.clone());
        tokio::spawn(async move {
            loop {
                beat(&ws, &id);
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        })
    };
    let Ok(helper) = load(ws, &id) else {
        heart.abort();
        return;
    };
    let history_path = root(ws).join(&id).join("history.json");
    let mut history: Vec<Message> =
        std::fs::read_to_string(&history_path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut first = if helper.turns == 0 { Some(helper.task.clone()) } else { None };
    loop {
        if stopped(ws, &id) {
            break;
        }
        let prompt = match first.take() {
            Some(task) => task,
            None => match next_message(ws, &id, IDLE).await {
                Some(text) => text,
                None => break,
            },
        };
        set_status(ws, &id, "working");
        let turns = load(ws, &id).map(|h| h.turns).unwrap_or(0);
        let result = if helper.agent == "cascade" {
            cascade_turn(ws, &id, &mut history, &prompt).await
        } else {
            outside_turn(ws, &id, &helper.agent, &prompt, turns > 0).await
        };
        let _ = change(ws, &id, |h| h.turns += 1);
        let _ = std::fs::write(&history_path, serde_json::to_vec(&history).unwrap_or_default());
        if stopped(ws, &id) {
            break;
        }
        match result {
            Ok(text) => {
                let _ = report(
                    ws,
                    &id,
                    "report",
                    if text.trim().is_empty() { "(finished without a reply)" } else { &text },
                );
                set_status(ws, &id, "done");
            }
            Err(error) => {
                let _ = report(ws, &id, "failed", &format!("{error:#}"));
                set_status(ws, &id, "failed");
            }
        }
    }
    if stopped(ws, &id) {
        set_status(ws, &id, "stopped");
    }
    heart.abort();
    let _ = std::fs::remove_file(root(ws).join(&id).join("alive"));
}

fn note(id: &str) -> String {
    format!(
        "You are helper {id}, working in the background on a task someone handed you. Work on your own until it is done; nobody watches you live. Your final answer is sent back to whoever started you, so end with a short report: what you did, what changed, what is left."
    )
}

fn yes(answer: &str) -> bool {
    matches!(
        answer.trim().to_ascii_lowercase().trim_end_matches(['.', '!']),
        "allow" | "yes" | "y" | "ok" | "go" | "approve" | "evet" | "tamam"
    )
}

async fn cascade_turn(workspace: &Path, id: &str, history: &mut Vec<Message>, prompt: &str) -> Result<String> {
    let reference =
        crate::model::adapter::default_reference(workspace).context("no model is set up; pick one in Cascade first")?;
    let (backend, _) = crate::model::adapter::resolve(workspace, &reference, false, crate::config::Effort::Medium)?;
    let instructions = format!("{}\n\n{}", crate::skills::system_instructions(workspace, "code")?, note(id));
    let web = crate::network::load(workspace).map(|p| p.mode != crate::network::Mode::Deny).unwrap_or(false);
    let mut turn = Turn::with_backend(workspace, backend, web, &instructions, history.clone(), prompt)?;
    turn.enable_memory();
    turn.enable_work();
    turn.set_mode(crate::config::load(workspace)?.permissions);
    let cancel = turn.cancel_handle();
    let watcher = {
        let (ws, id, cancel) = (workspace.to_path_buf(), id.to_string(), cancel.clone());
        tokio::spawn(async move {
            while !stopped(&ws, &id) {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            cancel.store(true, Ordering::SeqCst);
        })
    };
    let (ws, who) = (workspace.to_path_buf(), id.to_string());
    turn.listen(Arc::new(move |event| {
        if let Stream::Text(chunk) = event {
            log_line(&ws, &who, &chunk);
        }
    }));
    let mut step = turn.advance().await;
    let reply = loop {
        match step {
            Ok(Step::Reply(text)) => break Ok(crate::tools::agent::take_thinking(&text).1),
            Ok(Step::Paused(pause)) => break Ok(pause.message()),
            Ok(Step::Approval(requests)) => {
                let asks = requests
                    .iter()
                    .map(|r| format!("{} {} ({})", r.tool, r.outgoing.join(" "), r.reason))
                    .collect::<Vec<_>>()
                    .join("; ");
                report(workspace, id, "question", &format!("I want to: {asks}. Reply allow or deny."))?;
                set_status(workspace, id, "waiting");
                let allow = next_message(workspace, id, IDLE).await.is_some_and(|a| yes(&a));
                set_status(workspace, id, "working");
                log_line(workspace, id, if allow { "\n[allowed]\n" } else { "\n[declined]\n" });
                step = turn.answer(allow).await;
            }
            Err(error) => break Err(error),
        }
    };
    watcher.abort();
    if cancel.load(Ordering::SeqCst) {
        bail!("stopped");
    }
    let reply = reply?;
    log_line(workspace, id, "\n");
    history.push(Message::new("user", prompt.to_string()));
    history.push(Message::new("assistant", reply.clone()));
    Ok(reply)
}

/// One run of a coding agent without its interface; the prompt goes in on stdin, so no shell quoting is involved.
async fn outside_turn(workspace: &Path, id: &str, agent: &str, prompt: &str, resume: bool) -> Result<String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let found = crate::agents::find(agent)?;
    let program = crate::agents::locate(found.program)
        .with_context(|| format!("{} is not installed; install it with {}", found.name, found.install))?;
    let args: &[&str] = match (agent, resume) {
        ("claude", false) => &["-p"],
        ("claude", true) => &["-c", "-p"],
        ("codex", false) => &["exec", "-"],
        ("codex", true) => &["exec", "resume", "--last", "-"],
        _ => bail!("{agent} cannot be a helper"),
    };
    let cli = crate::agents::locate("cascade")
        .map(|_| " To send an update before you finish, run: cascade herd report \"<text>\".".to_string())
        .unwrap_or_default();
    let input = if resume { prompt.to_string() } else { format!("{prompt}\n\n({}{cli})", note(id)) };
    let mut command = tokio::process::Command::new(&program);
    command
        .args(args)
        .current_dir(workspace)
        .env(ENV_ID, id)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let mut child = command.spawn().with_context(|| format!("could not start {}", found.name))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input.as_bytes()).await?;
    }
    let mut stdout = child.stdout.take().context("no output")?;
    let mut stderr = child.stderr.take().context("no error output")?;
    let (ws, who) = (workspace.to_path_buf(), id.to_string());
    let reader = tokio::spawn(async move {
        let mut all = Vec::new();
        let mut buffer = [0u8; 4096];
        while let Ok(n) = stdout.read(&mut buffer).await {
            if n == 0 {
                break;
            }
            log_line(&ws, &who, &String::from_utf8_lossy(&buffer[..n]));
            all.extend_from_slice(&buffer[..n]);
        }
        String::from_utf8_lossy(&all).into_owned()
    });
    let errors = tokio::spawn(async move {
        let mut all = String::new();
        let _ = stderr.read_to_string(&mut all).await;
        all
    });
    let status = loop {
        tokio::select! {
            status = child.wait() => break status?,
            _ = tokio::time::sleep(Duration::from_secs(1)) => if stopped(workspace, id) {
                let _ = child.kill().await;
                bail!("stopped");
            },
        }
    };
    let out = reader.await.unwrap_or_default();
    let err = errors.await.unwrap_or_default();
    if !status.success() {
        let tail: String = err.chars().rev().take(2000).collect::<Vec<_>>().into_iter().rev().collect();
        bail!("{} exited with {status}: {}", found.name, tail.trim());
    }
    let skip = out.chars().count().saturating_sub(REPORT_CHARS);
    Ok(out.chars().skip(skip).collect::<String>().trim().to_string())
}

#[derive(clap::Subcommand, Debug)]
pub enum HerdCommand {
    /// Start a helper on a task: `cascade herd run --agent claude "review my diff"`.
    #[doc = " Start a helper on a task: `cascade herd run --agent claude \"review my diff\"`."]
    Run {
        #[arg(long, default_value = "cascade")]
        agent: String,
        task: Vec<String>,
    },
    /// Steer a helper or answer its question.
    #[doc = " Steer a helper or answer its question."]
    Send {
        id: String,
        message: Vec<String>,
    },
    /// Every helper and what it is doing.
    #[doc = " Every helper and what it is doing."]
    Ls,
    /// What a helper printed or said.
    #[doc = " What a helper printed or said."]
    Log {
        id: String,
    },
    /// A helper's reports.
    #[doc = " A helper's reports."]
    Reports {
        id: String,
    },
    /// Wait for new reports from the helpers you started.
    #[doc = " Wait for new reports from the helpers you started."]
    Wait {
        #[arg(long, default_value_t = 600)]
        seconds: u64,
    },
    /// Inside a helper: send an update to whoever started it.
    #[doc = " Inside a helper: send an update to whoever started it."]
    Report {
        text: Vec<String>,
    },
    Stop {
        id: String,
    },
    /// Forget a helper that is not running.
    #[doc = " Forget a helper that is not running."]
    Rm {
        id: String,
    },
    #[command(hide = true)]
    Worker {
        id: String,
    },
}

pub async fn handle(workspace: &Path, command: HerdCommand) -> Result<()> {
    let me = std::env::var(ENV_ID).ok();
    match command {
        HerdCommand::Run { agent, task } => {
            let helper = start(workspace, &agent, &task.join(" "), me)?;
            println!("{}", helper.id);
        }
        HerdCommand::Send { id, message } => {
            send(workspace, &id, &message.join(" "))?;
        }
        HerdCommand::Ls => {
            for h in list(workspace) {
                let task: String = h.task.chars().take(60).collect();
                println!("{:<5} {:<8} {:<8} {}", h.id, h.status, h.agent, task.replace('\n', " "));
            }
        }
        HerdCommand::Log { id } => println!("{}", log(workspace, &id, 200_000)?),
        HerdCommand::Reports { id } => println!("{}", render(&reports(workspace, &id)?)),
        HerdCommand::Wait { seconds } => println!("{}", render(&wait(workspace, me.as_deref(), seconds).await?)),
        HerdCommand::Report { text } => {
            let id = me.context("cascade herd report runs inside a helper")?;
            report(workspace, &id, "note", &text.join(" "))?;
        }
        HerdCommand::Stop { id } => {
            stop(workspace, &id)?;
        }
        HerdCommand::Rm { id } => remove(workspace, &id)?,
        HerdCommand::Worker { id } => {
            // The worker process belongs to this helper, so helpers it starts report to it.
            // SAFETY: set once at the start of the worker process, before anything reads the environment.
            unsafe { std::env::set_var(ENV_ID, &id) };
            drive(workspace.to_path_buf(), id).await;
        }
    }
    Ok(())
}
