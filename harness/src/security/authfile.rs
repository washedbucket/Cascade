//! Permission files: allow and deny rules for tools, paths and hosts read from the user's and the workspace's files; a
//! workspace file can tighten at once but widens only after approval.

use super::guard::{Action, ActionKind, Decision};
use anyhow::{Result, ensure};
use extras::sha2::{Digest, Sha256};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const FILE: &str = "AUTH.md";
const MAX_BYTES: u64 = 64 * 1024;
const MAX_RULES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Deny,
    Ask,
    Allow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Subject {
    Path,
    Command,
    Domain,
    Connector,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Rule {
    pub effect: Effect,
    pub subject: Subject,
    pub pattern: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthFile {
    pub rules: Vec<Rule>,
    pub problems: Vec<String>,
    pub fingerprint: String,
    pub approved: bool,
}

impl AuthFile {
    pub fn widens(&self) -> bool {
        self.rules.iter().any(|r| r.effect == Effect::Allow)
    }
}

pub fn parse(text: &str) -> (Vec<Rule>, Vec<String>) {
    let mut rules = Vec::new();
    let mut problems = Vec::new();
    let mut effect = None;
    let mut in_code = false;
    for (index, line) in text.lines().enumerate() {
        let line_number = index + 1;
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code || trimmed.is_empty() {
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix('#') {
            let heading = heading.trim_start_matches('#').trim().to_ascii_lowercase();
            effect = match heading.split_whitespace().next().unwrap_or("") {
                "deny" | "never" | "forbid" | "block" => Some(Effect::Deny),
                "ask" | "confirm" | "approve" => Some(Effect::Ask),
                "allow" | "always" | "trust" => Some(Effect::Allow),
                _ => None,
            };
            continue;
        }
        let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) else { continue };
        let Some(effect) = effect else {
            problems.push(format!("line {line_number}: a rule must sit under a Deny, Ask or Allow heading"));
            continue;
        };
        let Some((kind, pattern)) = item.split_once(':') else {
            problems.push(format!("line {line_number}: write rules as `kind: pattern`"));
            continue;
        };
        let subject = match kind.trim().to_ascii_lowercase().as_str() {
            "path" | "file" | "files" => Subject::Path,
            "command" | "run" | "shell" => Subject::Command,
            "domain" | "site" | "host" => Subject::Domain,
            "connector" => Subject::Connector,
            "tool" => Subject::Tool,
            other => {
                problems.push(format!("line {line_number}: unknown rule kind {other}"));
                continue;
            }
        };
        let pattern = pattern.trim().trim_matches('`').trim().to_string();
        if pattern.is_empty() || pattern.len() > 300 || pattern.chars().any(char::is_control) {
            problems.push(format!("line {line_number}: the pattern is empty or too long"));
            continue;
        }
        if effect == Effect::Allow && matches!(pattern.as_str(), "*" | "**" | "*/**" | "**/*") {
            problems.push(format!("line {line_number}: allowing everything is not accepted; list what to allow"));
            continue;
        }
        if rules.len() >= MAX_RULES {
            problems.push(format!("only the first {MAX_RULES} rules are used"));
            break;
        }
        rules.push(Rule { effect, subject, pattern, line: line_number });
    }
    (rules, problems)
}

fn approvals_path() -> PathBuf {
    crate::config::root().join("auth-approvals.json")
}

fn workspace_key(workspace: &Path) -> String {
    std::fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf()).to_string_lossy().to_lowercase()
}

fn approvals() -> BTreeMap<String, String> {
    std::fs::read(approvals_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn load(workspace: &Path) -> Option<AuthFile> {
    let path = workspace.join(FILE);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Some(AuthFile {
            rules: Vec::new(),
            problems: vec![format!("{FILE} must be a regular file under {MAX_BYTES} bytes")],
            fingerprint: String::new(),
            approved: false,
        });
    }
    let bytes = std::fs::read(&path).ok()?;
    let fingerprint: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    let (rules, problems) = parse(&String::from_utf8_lossy(&bytes));
    let approved = approvals().get(&workspace_key(workspace)) == Some(&fingerprint);
    Some(AuthFile { rules, problems, fingerprint, approved })
}

pub fn approve(workspace: &Path, fingerprint: &str) -> Result<()> {
    let current = load(workspace).ok_or_else(|| anyhow::anyhow!("there is no {FILE} in this workspace"))?;
    ensure!(current.fingerprint == fingerprint, "{FILE} changed since you reviewed it; review it again");
    let mut all = approvals();
    all.insert(workspace_key(workspace), fingerprint.to_string());
    std::fs::create_dir_all(crate::config::root())?;
    crate::config::write_atomic(&approvals_path(), &serde_json::to_vec_pretty(&all)?)
}

pub fn revoke(workspace: &Path) -> Result<()> {
    let mut all = approvals();
    if all.remove(&workspace_key(workspace)).is_some() {
        crate::config::write_atomic(&approvals_path(), &serde_json::to_vec_pretty(&all)?)?;
    }
    Ok(())
}

fn host_of(target: &str) -> Option<String> {
    url::Url::parse(target)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        .or_else(|| (!target.contains('/') && target.contains('.')).then(|| target.to_ascii_lowercase()))
}

fn relative(workspace: &Path, target: &str) -> String {
    let path = Path::new(target);
    let relative = path.strip_prefix(workspace).unwrap_or(path);
    relative.to_string_lossy().replace('\\', "/").trim_start_matches("./").to_string()
}

fn path_matches(pattern: &str, path: &str) -> bool {
    let pattern = pattern.trim_start_matches("./").trim_start_matches('/');
    if crate::routines::glob(pattern, path) {
        return true;
    }
    if let Some(directory) = pattern.strip_suffix("/**") {
        return path == directory || path.starts_with(&format!("{directory}/"));
    }
    !pattern.contains(['*', '?'])
        && (path == pattern || path.starts_with(&format!("{}/", pattern.trim_end_matches('/'))))
}

pub fn matches(rule: &Rule, workspace: &Path, action: &Action) -> bool {
    match rule.subject {
        Subject::Path => {
            matches!(action.kind, ActionKind::Read | ActionKind::Write | ActionKind::Delete)
                && !action.target.is_empty()
                && path_matches(&rule.pattern, &relative(workspace, &action.target))
        }
        Subject::Command => {
            action.kind == ActionKind::Execute && {
                let command = if action.detail.is_empty() {
                    action.target.to_ascii_lowercase()
                } else {
                    action.detail.to_ascii_lowercase()
                };
                let pattern = rule.pattern.to_ascii_lowercase();
                if pattern.contains('*') {
                    crate::routines::glob(&pattern, &command)
                } else {
                    command.split_whitespace().collect::<Vec<_>>().join(" ").starts_with(&pattern)
                }
            }
        }
        Subject::Domain => host_of(&action.target)
            .is_some_and(|host| crate::network::matches_domain(&host, rule.pattern.trim_start_matches("*."))),
        Subject::Connector => {
            action.kind == ActionKind::Connector && crate::routines::glob(&rule.pattern, &action.tool)
        }
        Subject::Tool => crate::routines::glob(&rule.pattern, &action.tool),
    }
}

pub fn apply(
    workspace: &Path,
    action: &Action,
    decision: Decision,
    critical: bool,
    tainted: bool,
    reasons: &mut Vec<String>,
) -> Decision {
    let Some(file) = load(workspace) else { return decision };
    let hit = |effect: Effect| file.rules.iter().find(|r| r.effect == effect && matches(r, workspace, action));
    if let Some(rule) = hit(Effect::Deny) {
        reasons.insert(0, format!("{FILE} line {} denies this ({})", rule.line, rule.pattern));
        return Decision::Deny;
    }
    if let Some(rule) = hit(Effect::Ask) {
        if decision == Decision::Allow {
            reasons.push(format!("{FILE} line {} asks before this ({})", rule.line, rule.pattern));
            return Decision::Ask;
        }
        return decision;
    }
    if decision == Decision::Ask
        && !critical
        && !tainted
        && file.approved
        && let Some(rule) = hit(Effect::Allow)
    {
        reasons.push(format!("allowed by your approved {FILE} line {} ({})", rule.line, rule.pattern));
        return Decision::Allow;
    }
    decision
}
