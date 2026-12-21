//! Wrap-up notes: what a session was doing, saved to the project memory before older messages leave the context
//! (compaction) and after Cascade stopped mid-turn (a crash, a kill, a power cut), so the next chat can pick up the
//! thread instead of starting blind.
//!
//! The note is built from the transcript itself, without a model call, so it can be written when no model is
//! reachable or the process is going down. A marker file per running turn tells the next start which turns never
//! finished.

use crate::session::{self, Message};
use anyhow::Result;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const MAX_ITEMS: usize = 8;
const MAX_LINE: usize = 220;

fn markers(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("running")
}

fn clip(text: &str, limit: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= limit {
        return line;
    }
    let mut out: String = line.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn is_user(message: &Message) -> bool {
    matches!(message.role.as_str(), "user" | "you")
}

fn is_assistant(message: &Message) -> bool {
    matches!(message.role.as_str(), "assistant" | "cascade")
}

/// Paths and code names mentioned in the talk: what the session worked on.
fn touched(messages: &[Message]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for message in messages.iter().rev() {
        for word in message.content.split(|c: char| c.is_whitespace() || "`'\"()[]{}<>,;".contains(c)) {
            let word = word.trim_end_matches([':', '.', '!', '?']);
            let looks_like_path = word.contains('/')
                && word.rsplit('/').next().is_some_and(|last| last.contains('.') && last.len() > 2)
                && !word.starts_with("http")
                && word.len() < 120;
            if looks_like_path && seen.insert(word.to_string()) {
                out.push(word.to_string());
                if out.len() >= MAX_ITEMS {
                    return out;
                }
            }
        }
    }
    out
}

/// Lines that read as decisions, open tasks or failures, newest first.
fn pick(messages: &[Message], test: impl Fn(&str) -> bool) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for message in messages.iter().rev().filter(|m| is_assistant(m) || is_user(m) || m.role == "tool") {
        for line in message.content.lines().rev() {
            let line = line.trim().trim_start_matches(['-', '*', '•', ' ']);
            if line.len() < 8 || !test(line) {
                continue;
            }
            let line = clip(line, MAX_LINE);
            if seen.insert(line.clone()) {
                out.push(line);
                if out.len() >= MAX_ITEMS {
                    return out;
                }
            }
        }
    }
    out
}

/// A short Markdown digest of a stretch of conversation.
pub fn digest(messages: &[Message]) -> String {
    let mut out = String::new();
    if let Some(goal) = messages.iter().rev().find(|m| is_user(m)) {
        out.push_str(&format!("**Last request:** {}\n", clip(&goal.content, 400)));
    }
    if let Some(first) = messages.iter().find(|m| is_user(m))
        && messages.iter().filter(|m| is_user(m)).count() > 1
    {
        out.push_str(&format!("**Started with:** {}\n", clip(&first.content, 300)));
    }
    if let Some(reply) = messages.iter().rev().find(|m| is_assistant(m)) {
        out.push_str(&format!("**Last answer:** {}\n", clip(&reply.content, 400)));
    }
    let lower = |l: &str| l.to_lowercase();
    let decisions = pick(messages, |l| {
        let l = lower(l);
        ["decided", "we will", "i'll use", "chose", "going with", "karar", "seçtim", "kullanacağım"]
            .iter()
            .any(|k| l.contains(k))
    });
    let open = pick(messages, |l| {
        l.starts_with("[ ]")
            || l.starts_with("- [ ]")
            || lower(l).starts_with("todo")
            || lower(l).starts_with("next:")
            || lower(l).starts_with("sırada")
    });
    let failures = pick(messages, |l| {
        let l = lower(l);
        (l.starts_with("error") || l.contains("failed") || l.contains("panicked") || l.contains("hata"))
            && !l.contains("no error")
    });
    let files = touched(messages);
    for (title, items) in
        [("Decisions", decisions), ("Still open", open), ("Problems seen", failures), ("Files involved", files)]
    {
        if items.is_empty() {
            continue;
        }
        out.push_str(&format!("\n**{title}:**\n"));
        for item in items {
            out.push_str(&format!("- {item}\n"));
        }
    }
    out
}

/// Saves a digest of messages that are about to leave the context.
pub fn before_compaction(memory_root: &Path, dropped: &[Message]) -> Result<()> {
    if dropped.iter().filter(|m| is_user(m) || is_assistant(m)).count() < 2 {
        return Ok(());
    }
    crate::brain::record_session(
        memory_root,
        &format!("Wrap-up before older messages left the context.\n\n{}", digest(dropped)),
    )
    .map(|_| ())
}

/// Marks a turn of `session_id` as running; `finish` removes the mark. A mark left behind means the process died.
pub fn begin(workspace: &Path, session_id: &str) -> Result<()> {
    session::validate_id(session_id)?;
    std::fs::create_dir_all(markers(workspace))?;
    std::fs::write(markers(workspace).join(format!("{session_id}.{}", std::process::id())), session_id)?;
    Ok(())
}

pub fn finish(workspace: &Path, session_id: &str) {
    let _ = std::fs::remove_file(markers(workspace).join(format!("{session_id}.{}", std::process::id())));
}

fn alive(pid: u32) -> bool {
    if pid == std::process::id() {
        return true;
    }
    let mut system = sysinfo::System::new();
    system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[sysinfo::Pid::from_u32(pid)]), true);
    system.process(sysinfo::Pid::from_u32(pid)).is_some()
}

/// At start-up: writes a wrap-up note for every turn whose process is gone and clears its mark. Returns the
/// sessions that were recovered.
pub fn recover(workspace: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(markers(workspace)) else { return Vec::new() };
    let mut recovered = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some((session_id, pid)) = name.rsplit_once('.') else { continue };
        let Ok(pid) = pid.parse::<u32>() else { continue };
        if alive(pid) {
            continue;
        }
        let _ = std::fs::remove_file(entry.path());
        let Ok(session) = session::load(workspace, session_id) else { continue };
        if session.temporary {
            continue;
        }
        let root = session
            .project
            .as_deref()
            .map(|id| crate::projects::memory_root(workspace, id))
            .unwrap_or_else(|| workspace.to_path_buf());
        let note = format!(
            "Wrap-up after Cascade stopped in the middle of a turn in \"{}\" (chat {session_id}); the last reply may be missing or cut off.\n\n{}",
            session.title,
            digest(&session.messages)
        );
        if crate::brain::record_session(&root, &note).is_ok() {
            recovered.push(session_id.to_string());
        }
    }
    recovered
}

/// For a panic hook: saves a wrap-up for the given transcript right away.
pub fn on_crash(memory_root: &Path, title: &str, messages: &[Message]) {
    if messages.is_empty() {
        return;
    }
    let _ = crate::brain::record_session(
        memory_root,
        &format!("Wrap-up written while Cascade was crashing in \"{title}\".\n\n{}", digest(messages)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(role: &str, text: &str) -> Message {
        Message::new(role, text.to_string())
    }

    #[test]
    fn digest_keeps_goal_decisions_open_items_and_files() {
        let talk = vec![
            message("user", "Add login to the API server"),
            message(
                "assistant",
                "I'll use argon2 for hashing. We will keep sessions in Redis.\n- [ ] add rate limiting\nChanged src/auth/login.rs and tests/login.rs.",
            ),
            message("tool", "error: test login::rejects_bad_password failed"),
            message("user", "Now fix the failing test"),
            message("assistant", "Fixed the comparison in src/auth/login.rs."),
        ];
        let text = digest(&talk);
        assert!(text.contains("**Last request:** Now fix the failing test"), "{text}");
        assert!(text.contains("**Started with:** Add login to the API server"));
        assert!(text.contains("We will keep sessions in Redis"));
        assert!(text.contains("[ ] add rate limiting"));
        assert!(text.contains("rejects_bad_password failed"));
        assert!(text.contains("src/auth/login.rs"));
    }

    #[test]
    fn unfinished_turns_are_recovered_once() {
        let dir = extras::tmp::tempdir().unwrap();
        let workspace = dir.path();
        let chat = session::Session {
            id: "chat1".into(),
            title: "Login work".into(),
            model: None,
            mode: "code".into(),
            messages: vec![message("user", "Add login"), message("assistant", "Working on src/auth/login.rs")],
            updated_at: chrono::Utc::now(),
            pinned: false,
            archived: false,
            forked_from: None,
            project: None,
            temporary: false,
            redo: None,
        };
        session::save(workspace, &chat).unwrap();
        // A mark from a process that no longer exists.
        std::fs::create_dir_all(markers(workspace)).unwrap();
        std::fs::write(markers(workspace).join("chat1.4000000"), "chat1").unwrap();
        // And one from this process, which is still running.
        begin(workspace, "chat1").unwrap();
        assert_eq!(recover(workspace), vec!["chat1".to_string()]);
        assert!(recover(workspace).is_empty());
        let brief = crate::brain::brief(workspace).unwrap();
        assert!(brief.contains("stopped in the middle of a turn"), "{brief}");
        finish(workspace, "chat1");
        assert!(std::fs::read_dir(markers(workspace)).unwrap().next().is_none());
    }
}
