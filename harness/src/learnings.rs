//! Learnings: what a team decided about the code and what it ruled out, kept as Markdown under `docs/learnings/` so
//! they are committed with the code and reviewed in pull requests (Trail-Code keeps them the same way). Each names
//! the files it touches; coding turns get the ones that touch the code they are about to read, and `check` tests a
//! branch's changes against them before a pull request.

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::path::{Path, PathBuf};

const MAX_LEARNINGS: usize = 2000;
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Learning {
    /// The file name inside `docs/learnings/`.
    pub file: String,
    pub title: String,
    pub decided: String,
    pub ruled_out: String,
    /// Paths, folders (ending in `/`) or simple globs (`src/net/*.rs`) the learning is about.
    pub touches: Vec<String>,
}

pub fn dir(workspace: &Path) -> PathBuf {
    workspace.join("docs").join("learnings")
}

fn slug(title: &str) -> String {
    let slug: String = title.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let slug = slug.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    slug.chars().take(60).collect()
}

/// Reads one learning file: optional front matter (`title:`, `touches:`), then `## Decided` and `## Ruled out`
/// sections. Text outside the sections counts as decided, so a hand-written note still works.
pub fn parse(file: &str, text: &str) -> Learning {
    let mut title = String::new();
    let mut touches = Vec::new();
    let mut body = text;
    if let Some(rest) = text.strip_prefix("---\n")
        && let Some((front, after)) = rest.split_once("\n---")
    {
        for line in front.lines() {
            if let Some(value) = line.strip_prefix("title:") {
                title = value.trim().trim_matches('"').to_string();
            } else if let Some(value) = line.strip_prefix("touches:") {
                touches = value
                    .trim()
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .split(',')
                    .map(|t| t.trim().trim_matches('"').to_string())
                    .filter(|t| !t.is_empty())
                    .collect();
            } else if let Some(item) = line.trim_start().strip_prefix("- ").filter(|_| line.starts_with(' ')) {
                touches.push(item.trim().trim_matches('"').to_string());
            }
        }
        body = after.trim_start_matches('\n');
    }
    let (mut decided, mut ruled_out) = (String::new(), String::new());
    let mut into_ruled = false;
    for line in body.lines() {
        let heading = line.trim().to_ascii_lowercase();
        if let Some(name) = heading.strip_prefix("# ").filter(|_| title.is_empty()) {
            title = line.trim()[2..].trim().to_string();
            let _ = name;
            continue;
        }
        if heading.starts_with("## ") {
            into_ruled = heading.contains("ruled out") || heading.contains("rejected") || heading.contains("not to");
            continue;
        }
        let target = if into_ruled { &mut ruled_out } else { &mut decided };
        target.push_str(line);
        target.push('\n');
    }
    if title.is_empty() {
        title = file.trim_end_matches(".md").replace('-', " ");
    }
    Learning {
        file: file.to_string(),
        title,
        decided: decided.trim().to_string(),
        ruled_out: ruled_out.trim().to_string(),
        touches,
    }
}

pub fn load(workspace: &Path) -> Result<Vec<Learning>> {
    let Ok(entries) = std::fs::read_dir(dir(workspace)) else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for entry in entries.flatten().take(MAX_LEARNINGS) {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "md") || entry.metadata().map(|m| m.len() > MAX_BYTES).unwrap_or(true) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        out.push(parse(&entry.file_name().to_string_lossy(), &text));
    }
    out.sort_by(|a, b| a.file.cmp(&b.file));
    Ok(out)
}

pub fn save(workspace: &Path, title: &str, decided: &str, ruled_out: &str, touches: &[String]) -> Result<PathBuf> {
    ensure!(!title.trim().is_empty() && title.len() <= 200, "a learning needs a title of 1 to 200 bytes");
    ensure!(!decided.trim().is_empty(), "a learning needs what was decided");
    for touch in touches {
        ensure!(!touch.contains("..") && !touch.starts_with('/'), "touches must be paths inside the repository");
    }
    let folder = dir(workspace);
    std::fs::create_dir_all(&folder).with_context(|| format!("could not create {}", folder.display()))?;
    let base = slug(title);
    let base = if base.is_empty() { "learning".to_string() } else { base };
    let mut path = folder.join(format!("{base}.md"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{base}-{n}.md"));
        n += 1;
    }
    let mut text = format!(
        "---\ntitle: {}\ntouches: [{}]\n---\n\n## Decided\n\n{}\n",
        title.trim(),
        touches.join(", "),
        decided.trim()
    );
    if !ruled_out.trim().is_empty() {
        text.push_str(&format!("\n## Ruled out\n\n{}\n", ruled_out.trim()));
    }
    std::fs::write(&path, text)?;
    Ok(path)
}

/// Whether `path` falls under a `touches` entry: the same path, a folder that holds it, or a glob where `*` stands
/// for any run of characters inside one path segment and `**` for any run of segments.
pub fn covers(pattern: &str, path: &str) -> bool {
    let pattern = pattern.trim().trim_start_matches("./");
    if pattern.ends_with('/') {
        return path.starts_with(pattern);
    }
    if !pattern.contains('*') {
        return path == pattern || path.starts_with(&format!("{pattern}/"));
    }
    glob(pattern.as_bytes(), path.as_bytes())
}

fn glob(pattern: &[u8], text: &[u8]) -> bool {
    match pattern.first() {
        None => text.is_empty(),
        Some(b'*') if pattern.get(1) == Some(&b'*') => {
            let rest = pattern[2..].strip_prefix(b"/").unwrap_or(&pattern[2..]);
            (0..=text.len()).any(|i| (i == 0 || text[i - 1] == b'/') && glob(rest, &text[i..]))
        }
        Some(b'*') => {
            (0..=text.len()).take_while(|&i| i == 0 || text[i - 1] != b'/').any(|i| glob(&pattern[1..], &text[i..]))
        }
        Some(&c) => text.first() == Some(&c) && glob(&pattern[1..], &text[1..]),
    }
}

pub fn touching<'a>(learnings: &'a [Learning], paths: &[&str]) -> Vec<&'a Learning> {
    learnings.iter().filter(|l| l.touches.iter().any(|t| paths.iter().any(|p| covers(t, p)))).collect()
}

/// For coding turns: the learnings that touch the files about to be read, shortest form. `None` when none do.
pub fn briefing(workspace: &Path, paths: &[&str], budget_chars: usize) -> Option<String> {
    let all = load(workspace).ok()?;
    let found = touching(&all, paths);
    if found.is_empty() {
        return None;
    }
    let mut out =
        String::from("<learnings>\nDecisions recorded for this code (docs/learnings/); follow them or say why not:\n");
    for learning in found {
        let mut line = format!("- {}: {}", learning.title, learning.decided.lines().next().unwrap_or(""));
        if let Some(rejected) = learning.ruled_out.lines().next() {
            line.push_str(&format!(" Ruled out: {rejected}"));
        }
        line.push('\n');
        if out.len() + line.len() > budget_chars {
            break;
        }
        out.push_str(&line);
    }
    out.push_str("</learnings>");
    Some(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub learning: Learning,
    /// Changed files the learning touches.
    pub files: Vec<String>,
    /// Names the learning ruled out (written in backticks there) that the change adds back.
    pub reintroduced: Vec<String>,
}

impl Finding {
    pub fn describe(&self) -> String {
        let mut out = format!("{} ({}) touches {}", self.learning.title, self.learning.file, self.files.join(", "));
        if !self.reintroduced.is_empty() {
            out.push_str(&format!(
                "\n  conflict: adds back {} which it ruled out",
                self.reintroduced.iter().map(|r| format!("`{r}`")).collect::<Vec<_>>().join(", ")
            ));
        }
        out
    }
}

/// The names in backticks inside a piece of text.
fn ticked(text: &str) -> Vec<String> {
    text.split('`')
        .skip(1)
        .step_by(2)
        .map(str::trim)
        .filter(|t| !t.is_empty() && t.len() <= 80)
        .map(str::to_string)
        .collect()
}

pub fn check_patch(learnings: &[Learning], patch: &str) -> Vec<Finding> {
    let mut changed: Vec<String> = Vec::new();
    let mut added: Vec<(String, String)> = Vec::new();
    let mut current = String::new();
    for line in patch.lines() {
        if let Some(path) = line.strip_prefix("+++ ") {
            current = path.strip_prefix("b/").unwrap_or(path).to_string();
            if current != "/dev/null" {
                changed.push(current.clone());
            }
        } else if let Some(text) = line.strip_prefix('+') {
            added.push((current.clone(), text.to_string()));
        }
    }
    let mut out = Vec::new();
    for learning in learnings {
        let files: Vec<String> =
            changed.iter().filter(|p| learning.touches.iter().any(|t| covers(t, p))).cloned().collect();
        let names = ticked(&learning.ruled_out);
        let reintroduced: Vec<String> = names
            .into_iter()
            .filter(|name| {
                added.iter().any(|(path, text)| {
                    (files.contains(path) || learning.touches.is_empty()) && text.contains(name.as_str())
                })
            })
            .collect();
        if !files.is_empty() || !reintroduced.is_empty() {
            out.push(Finding { learning: learning.clone(), files, reintroduced });
        }
    }
    out
}

pub fn check(workspace: &Path, base: &str) -> Result<Vec<Finding>> {
    let patch = crate::codegraph::diff_against(workspace, base)?;
    Ok(check_patch(&load(workspace)?, &patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learnings_round_trip_and_catch_what_they_ruled_out() {
        let dir = std::env::temp_dir().join(format!("cascade-learnings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = save(
            &dir,
            "Retry uploads with backoff",
            "Uploads retry three times with backoff.",
            "A fixed `sleep_ms(500)` loop; it hammered the server.",
            &["src/net/".into(), "src/upload.rs".into()],
        )
        .unwrap();
        assert!(path.ends_with("retry-uploads-with-backoff.md"));
        let all = load(&dir).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].touches, ["src/net/", "src/upload.rs"]);
        assert!(all[0].ruled_out.contains("sleep_ms"));
        assert_eq!(touching(&all, &["src/net/http.rs"]).len(), 1);
        assert!(touching(&all, &["src/other.rs"]).is_empty());
        let patch = "+++ b/src/upload.rs\n@@ -1,0 +1,2 @@\n+    sleep_ms(500);\n+    send();\n";
        let found = check_patch(&all, patch);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].reintroduced, ["sleep_ms(500)"]);
        assert!(
            covers("src/**/*.rs", "src/a/b/c.rs")
                && covers("src/*.rs", "src/c.rs")
                && !covers("src/*.rs", "src/a/c.rs")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
