//! Line diffs and file changes: a minimal diff of two texts, unified hunks for review, and what changed in the
//! workspace since a restore point.

use anyhow::Result;
use serde::Serialize;
use std::path::Path;

pub const MAX_EDIT_DISTANCE: usize = 20_000;
pub const MAX_DIFF_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Same,
    Added,
    Removed,
}

#[derive(Debug, Clone, Serialize)]
pub struct Line {
    pub kind: Kind,
    pub text: String,
    pub old: Option<usize>,
    pub new: Option<usize>,
}

fn myers(a: &[&str], b: &[&str]) -> Option<Vec<(Kind, usize, usize)>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (n + m) as usize;
    let offset = max as isize + 1;
    let mut v = vec![0isize; 2 * max + 3];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = false;
    for d in 0..=max.min(MAX_EDIT_DISTANCE) as isize {
        trace.push(v.clone());
        let mut k = -d;
        while k <= d {
            let index = (k + offset) as usize;
            let mut x =
                if k == -d || (k != d && v[index - 1] < v[index + 1]) { v[index + 1] } else { v[index - 1] + 1 };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[index] = x;
            if x >= n && y >= m {
                found = true;
                break;
            }
            k += 2;
        }
        if found {
            trace.push(v.clone());
            break;
        }
    }
    if !found {
        return None;
    }
    let mut ops = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (1..trace.len() - 1).rev() {
        let v = &trace[d];
        let d = d as isize;
        let k = x - y;
        let previous_k = if k == -d || (k != d && v[(k - 1 + offset) as usize] < v[(k + 1 + offset) as usize]) {
            k + 1
        } else {
            k - 1
        };
        let previous_x = v[(previous_k + offset) as usize];
        let previous_y = previous_x - previous_k;
        while x > previous_x && y > previous_y {
            x -= 1;
            y -= 1;
            ops.push((Kind::Same, x as usize, y as usize));
        }
        if x == previous_x {
            y -= 1;
            ops.push((Kind::Added, x as usize, y as usize));
        } else {
            x -= 1;
            ops.push((Kind::Removed, x as usize, y as usize));
        }
        x = previous_x;
        y = previous_y;
    }
    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        ops.push((Kind::Same, x as usize, y as usize));
    }
    ops.reverse();
    Some(ops)
}

pub fn diff(old: &str, new: &str) -> Vec<Line> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..].iter().rev().zip(b[prefix..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (middle_a, middle_b) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let mut out = Vec::with_capacity(a.len().max(b.len()));
    for (i, text) in a[..prefix].iter().enumerate() {
        out.push(Line { kind: Kind::Same, text: (*text).into(), old: Some(i + 1), new: Some(i + 1) });
    }
    match myers(middle_a, middle_b) {
        Some(ops) => {
            for (kind, x, y) in ops {
                let (old_no, new_no) = (prefix + x + 1, prefix + y + 1);
                out.push(match kind {
                    Kind::Same => Line { kind, text: middle_a[x].into(), old: Some(old_no), new: Some(new_no) },
                    Kind::Removed => Line { kind, text: middle_a[x].into(), old: Some(old_no), new: None },
                    Kind::Added => Line { kind, text: middle_b[y].into(), old: None, new: Some(new_no) },
                });
            }
        }
        None => {
            for (i, text) in middle_a.iter().enumerate() {
                out.push(Line { kind: Kind::Removed, text: (*text).into(), old: Some(prefix + i + 1), new: None });
            }
            for (i, text) in middle_b.iter().enumerate() {
                out.push(Line { kind: Kind::Added, text: (*text).into(), old: None, new: Some(prefix + i + 1) });
            }
        }
    }
    for i in 0..suffix {
        let (old_no, new_no) = (a.len() - suffix + i + 1, b.len() - suffix + i + 1);
        out.push(Line { kind: Kind::Same, text: a[old_no - 1].into(), old: Some(old_no), new: Some(new_no) });
    }
    out
}

#[derive(Debug, Clone, Serialize)]
pub struct Hunk {
    pub old_start: usize,
    pub new_start: usize,
    pub lines: Vec<Line>,
}

pub fn hunks(lines: &[Line], context: usize) -> Vec<Hunk> {
    let changed: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| l.kind != Kind::Same).map(|(i, _)| i).collect();
    let mut out: Vec<Hunk> = Vec::new();
    let mut index = 0;
    while index < changed.len() {
        let start = changed[index].saturating_sub(context);
        let mut end = (changed[index] + context + 1).min(lines.len());
        index += 1;
        while index < changed.len() && changed[index] <= end + context {
            end = (changed[index] + context + 1).min(lines.len());
            index += 1;
        }
        let slice = &lines[start..end];
        let old_start = slice.iter().find_map(|l| l.old).unwrap_or(0);
        let new_start = slice.iter().find_map(|l| l.new).unwrap_or(0);
        out.push(Hunk { old_start, new_start, lines: slice.to_vec() });
    }
    out
}

pub fn unified(path: &str, lines: &[Line]) -> String {
    let mut out = format!("--- a/{path}\n+++ b/{path}\n");
    for hunk in hunks(lines, 3) {
        let old_count = hunk.lines.iter().filter(|l| l.kind != Kind::Added).count();
        let new_count = hunk.lines.iter().filter(|l| l.kind != Kind::Removed).count();
        out.push_str(&format!("@@ -{},{old_count} +{},{new_count} @@\n", hunk.old_start, hunk.new_start));
        for line in hunk.lines {
            out.push(match line.kind {
                Kind::Same => ' ',
                Kind::Added => '+',
                Kind::Removed => '-',
            });
            out.push_str(&line.text);
            out.push('\n');
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Created,
    Changed,
    Deleted,
    Unchanged,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileChange {
    pub path: String,
    pub status: Status,
    pub added: usize,
    pub removed: usize,
    pub binary: bool,
    pub hunks: Vec<Hunk>,
}

fn text_of(bytes: &[u8]) -> Option<String> {
    if bytes.len() > MAX_DIFF_BYTES || bytes.iter().take(8192).any(|b| *b == 0) {
        return None;
    }
    String::from_utf8(bytes.to_vec()).ok()
}

pub fn compare(path: &str, before: Option<&[u8]>, after: Option<&[u8]>) -> FileChange {
    let status = match (before, after) {
        (None, Some(_)) => Status::Created,
        (Some(_), None) => Status::Deleted,
        (Some(a), Some(b)) if a == b => Status::Unchanged,
        (Some(_), Some(_)) => Status::Changed,
        (None, None) => Status::Unchanged,
    };
    let old = before.map(text_of);
    let new = after.map(text_of);
    let binary = matches!(old, Some(None)) || matches!(new, Some(None));
    if binary || status == Status::Unchanged {
        return FileChange { path: path.into(), status, added: 0, removed: 0, binary, hunks: Vec::new() };
    }
    let old = old.flatten().unwrap_or_default();
    let new = new.flatten().unwrap_or_default();
    let lines = diff(&old, &new);
    let added = lines.iter().filter(|l| l.kind == Kind::Added).count();
    let removed = lines.iter().filter(|l| l.kind == Kind::Removed).count();
    FileChange { path: path.into(), status, added, removed, binary, hunks: hunks(&lines, 3) }
}

pub fn since(workspace: &Path, restore_point: &str) -> Result<Vec<FileChange>> {
    let saved = crate::security::restore::snapshot(workspace, restore_point)?;
    let mut out = Vec::new();
    for (path, before) in saved {
        let current = crate::tools::workspace_path(workspace, &path).ok().and_then(|p| std::fs::read(p).ok());
        let change = compare(&path, before.as_deref(), current.as_deref());
        if change.status != Status::Unchanged {
            out.push(change);
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    pub created: Vec<String>,
    pub changed: Vec<String>,
    pub deleted: Vec<String>,
    pub added: usize,
    pub removed: usize,
}

pub fn summarize(changes: &[FileChange]) -> Summary {
    let mut summary = Summary::default();
    for change in changes {
        match change.status {
            Status::Created => summary.created.push(change.path.clone()),
            Status::Changed => summary.changed.push(change.path.clone()),
            Status::Deleted => summary.deleted.push(change.path.clone()),
            Status::Unchanged => {}
        }
        summary.added += change.added;
        summary.removed += change.removed;
    }
    summary
}
