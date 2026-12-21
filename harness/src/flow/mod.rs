//! Flows: small node graphs with triggers and declared capabilities, validated, stored and recorded run by run.

pub mod exec;

use anyhow::{Context, Result, bail, ensure};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const MAX_NODES: usize = 64;
pub const MAX_OUTPUT_BYTES: usize = 1 << 20;
pub const MAX_RUN_SECONDS: u64 = 900;
const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
const MAX_RUNS_KEPT: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Capability {
    NetworkPolicy,
    WorkspaceRead,
    WorkspaceWrite,
    ProcessSandbox,
    ProviderCall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TriggerKind {
    Manual,
    Schedule,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trigger {
    #[serde(default = "manual_trigger")]
    pub kind: TriggerKind,
    #[serde(default)]
    pub every_minutes: Option<u64>,
}

fn manual_trigger() -> TriggerKind {
    TriggerKind::Manual
}

impl Default for Trigger {
    fn default() -> Self {
        Self { kind: TriggerKind::Manual, every_minutes: None }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Position {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub needs: Vec<String>,
    #[serde(default)]
    pub with: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<Position>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Flow {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub trigger: Trigger,
    pub nodes: Vec<Node>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeRun {
    pub id: String,
    pub kind: String,
    pub ok: bool,
    #[serde(default)]
    pub skipped: bool,
    pub seconds: f64,
    pub output: BTreeMap<String, String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowRun {
    pub flow: String,
    pub started_at: chrono::DateTime<chrono::Utc>,
    pub seconds: f64,
    pub ok: bool,
    pub nodes: Vec<NodeRun>,
}

#[derive(Subcommand, Debug)]
pub enum FlowCommand {
    List,
    Show {
        name: String,
    },
    Validate {
        name: Option<String>,
    },
    Run {
        name: String,
        #[arg(long)]
        input: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    Runs {
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    Delete {
        name: String,
    },
    Tick,
}

pub fn directory(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("flows")
}

fn runs_path(workspace: &Path) -> PathBuf {
    directory(workspace).join("runs.json")
}

fn state_path(workspace: &Path) -> PathBuf {
    directory(workspace).join("state.json")
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn load(workspace: &Path, name: &str) -> Result<Flow> {
    ensure!(valid_name(name), "invalid flow name: {name}");
    let path = directory(workspace).join(format!("{name}.yaml"));
    let meta = std::fs::symlink_metadata(&path).with_context(|| format!("flow not found: {name}"))?;
    ensure!(meta.is_file(), "{} must be a regular file", path.display());
    ensure!(meta.len() <= MAX_MANIFEST_BYTES, "{} exceeds {MAX_MANIFEST_BYTES} bytes", path.display());
    let flow: Flow = extras::yaml::from_str(&std::fs::read_to_string(&path)?)
        .with_context(|| format!("invalid flow file {}", path.display()))?;
    validate(&flow)?;
    Ok(flow)
}

pub fn list(workspace: &Path) -> Vec<(String, Result<Flow>)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(directory(workspace)) else { return out };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().to_str().and_then(|name| name.strip_suffix(".yaml")).map(str::to_string))
        .collect();
    names.sort();
    for name in names {
        let loaded = load(workspace, &name);
        out.push((name, loaded));
    }
    out
}

pub fn validate(flow: &Flow) -> Result<()> {
    ensure!(valid_name(&flow.name), "invalid flow name: {}", flow.name);
    ensure!(!flow.nodes.is_empty(), "flow {} has no nodes", flow.name);
    ensure!(flow.nodes.len() <= MAX_NODES, "flow {} declares more than {MAX_NODES} nodes", flow.name);
    if flow.trigger.kind == TriggerKind::Schedule {
        let minutes = flow.trigger.every_minutes.context("scheduled flows need every_minutes")?;
        ensure!((1..=10_080).contains(&minutes), "every_minutes must be between 1 and 10080");
    }
    let mut seen = HashSet::new();
    for node in &flow.nodes {
        ensure!(valid_name(&node.id), "invalid node id: {}", node.id);
        ensure!(seen.insert(node.id.as_str()), "duplicate node id: {}", node.id);
        capability_for(&node.kind).with_context(|| format!("node {}", node.id))?;
    }
    let branches: HashSet<&str> =
        flow.nodes.iter().filter(|node| node.kind == "logic.if").map(|node| node.id.as_str()).collect();
    for node in &flow.nodes {
        for need in &node.needs {
            ensure!(seen.contains(need.as_str()), "node {} needs unknown node {need}", node.id);
            ensure!(need != &node.id, "node {} cannot depend on itself", node.id);
        }
        if node.branch.is_some() {
            ensure!(
                node.needs.iter().any(|need| branches.contains(need.as_str())),
                "node {} selects a branch but depends on no logic.if node",
                node.id
            );
        }
        if node.kind == "logic.if" {
            ensure!(node.with.contains_key("left"), "node {} requires the left argument", node.id);
            ensure!(
                Comparison::parse(node.with.get("operator").map(String::as_str).unwrap_or("equals")).is_some(),
                "node {} uses an unsupported operator",
                node.id
            );
        }
        if node.kind == "data.set" {
            ensure!(!node.with.is_empty(), "node {} sets no fields", node.id);
            for key in node.with.keys() {
                ensure!(valid_name(key), "node {} sets an invalid field name {key}", node.id);
            }
        }
    }
    order(flow)?;
    Ok(())
}

pub fn order(flow: &Flow) -> Result<Vec<usize>> {
    let index: BTreeMap<&str, usize> =
        flow.nodes.iter().enumerate().map(|(position, node)| (node.id.as_str(), position)).collect();
    let mut state = vec![0u8; flow.nodes.len()];
    let mut out = Vec::with_capacity(flow.nodes.len());
    fn visit(
        position: usize,
        flow: &Flow,
        index: &BTreeMap<&str, usize>,
        state: &mut Vec<u8>,
        out: &mut Vec<usize>,
    ) -> Result<()> {
        match state[position] {
            1 => bail!("flow has a dependency cycle at node {}", flow.nodes[position].id),
            2 => return Ok(()),
            _ => {}
        }
        state[position] = 1;
        for need in &flow.nodes[position].needs {
            let next = *index.get(need.as_str()).with_context(|| format!("unknown node {need}"))?;
            visit(next, flow, index, state, out)?;
        }
        state[position] = 2;
        out.push(position);
        Ok(())
    }
    for position in 0..flow.nodes.len() {
        visit(position, flow, &index, &mut state, &mut out)?;
    }
    Ok(out)
}

pub fn capability_for(kind: &str) -> Result<Capability> {
    Ok(match kind {
        "http.request" => Capability::NetworkPolicy,
        "llm.ask" => Capability::ProviderCall,
        "file.read" => Capability::WorkspaceRead,
        "file.write" => Capability::WorkspaceWrite,
        "shell.run" => Capability::ProcessSandbox,
        // Runs on a server the user marked for automation; checked again when the node runs.
        "remote.run" => Capability::NetworkPolicy,
        "text.template" | "json.extract" | "logic.if" | "data.set" => Capability::WorkspaceRead,
        other => bail!("unsupported node kind: {other}"),
    })
}

pub fn capabilities(flow: &Flow) -> Vec<Capability> {
    let mut out = Vec::new();
    for node in &flow.nodes {
        if let Ok(capability) = capability_for(&node.kind)
            && !out.contains(&capability)
        {
            out.push(capability);
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparison {
    Equals,
    NotEquals,
    Contains,
    StartsWith,
    Empty,
    NotEmpty,
    GreaterThan,
    LessThan,
}

impl Comparison {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "equals" => Self::Equals,
            "not-equals" => Self::NotEquals,
            "contains" => Self::Contains,
            "starts-with" => Self::StartsWith,
            "empty" => Self::Empty,
            "not-empty" => Self::NotEmpty,
            "greater-than" => Self::GreaterThan,
            "less-than" => Self::LessThan,
            _ => return None,
        })
    }

    pub fn evaluate(&self, left: &str, right: &str) -> bool {
        match self {
            Self::Equals => left == right,
            Self::NotEquals => left != right,
            Self::Contains => left.contains(right),
            Self::StartsWith => left.starts_with(right),
            Self::Empty => left.trim().is_empty(),
            Self::NotEmpty => !left.trim().is_empty(),
            Self::GreaterThan => match (left.trim().parse::<f64>(), right.trim().parse::<f64>()) {
                (Ok(left), Ok(right)) => left > right,
                _ => left > right,
            },
            Self::LessThan => match (left.trim().parse::<f64>(), right.trim().parse::<f64>()) {
                (Ok(left), Ok(right)) => left < right,
                _ => left < right,
            },
        }
    }
}

pub fn save(workspace: &Path, flow: &Flow) -> Result<PathBuf> {
    validate(flow)?;
    let directory = directory(workspace);
    std::fs::create_dir_all(&directory)?;
    let path = directory.join(format!("{}.yaml", flow.name));
    crate::config::write_atomic(&path, extras::yaml::to_string(flow)?.as_bytes())?;
    Ok(path)
}

pub fn remove(workspace: &Path, name: &str) -> Result<()> {
    ensure!(valid_name(name), "invalid flow name: {name}");
    let path = directory(workspace).join(format!("{name}.yaml"));
    let meta = std::fs::symlink_metadata(&path).with_context(|| format!("flow not found: {name}"))?;
    ensure!(meta.is_file(), "{} must be a regular file", path.display());
    std::fs::remove_file(&path)?;
    Ok(())
}

pub fn render(template: &str, context: &BTreeMap<String, String>) -> Result<String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 2..];
        let end = tail.find("}}").context("unclosed template placeholder")?;
        let key = tail[..end].trim();
        ensure!(!key.is_empty(), "empty template placeholder");
        ensure!(
            key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-'),
            "template placeholder {key} contains unsupported characters"
        );
        let value = context.get(key).with_context(|| format!("template placeholder {key} is not available"))?;
        out.push_str(value);
        ensure!(out.len() <= MAX_OUTPUT_BYTES, "rendered template exceeds {MAX_OUTPUT_BYTES} bytes");
        rest = &tail[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

pub fn save_run(workspace: &Path, run: &FlowRun) -> Result<()> {
    let path = runs_path(workspace);
    let mut runs: Vec<FlowRun> =
        if path.exists() { serde_json::from_slice(&std::fs::read(&path)?).unwrap_or_default() } else { Vec::new() };
    runs.push(run.clone());
    if runs.len() > MAX_RUNS_KEPT {
        let excess = runs.len() - MAX_RUNS_KEPT;
        runs.drain(..excess);
    }
    crate::config::write_atomic(&path, &serde_json::to_vec_pretty(&runs)?)
}

pub fn runs(workspace: &Path, limit: usize) -> Result<Vec<FlowRun>> {
    let path = runs_path(workspace);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut runs: Vec<FlowRun> = serde_json::from_slice(&std::fs::read(&path)?)?;
    runs.reverse();
    runs.truncate(limit);
    Ok(runs)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ScheduleState {
    #[serde(default)]
    last_run: BTreeMap<String, chrono::DateTime<chrono::Utc>>,
}

pub fn due_flows(workspace: &Path, now: chrono::DateTime<chrono::Utc>) -> Result<Vec<String>> {
    let state: ScheduleState = match std::fs::read(state_path(workspace)) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => ScheduleState::default(),
    };
    let mut due = Vec::new();
    for (name, loaded) in list(workspace) {
        let Ok(flow) = loaded else { continue };
        if flow.trigger.kind != TriggerKind::Schedule {
            continue;
        }
        let Some(minutes) = flow.trigger.every_minutes else { continue };
        let ready = match state.last_run.get(&name) {
            Some(last) => now.signed_duration_since(*last).num_minutes() >= minutes as i64,
            None => true,
        };
        if ready {
            due.push(name);
        }
    }
    Ok(due)
}

pub fn mark_ran(workspace: &Path, name: &str, now: chrono::DateTime<chrono::Utc>) -> Result<()> {
    let path = state_path(workspace);
    let mut state: ScheduleState = match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => ScheduleState::default(),
    };
    state.last_run.insert(name.to_string(), now);
    crate::config::write_atomic(&path, &serde_json::to_vec_pretty(&state)?)
}

pub struct Budget {
    started: Instant,
    limit: Duration,
}

impl Budget {
    pub fn new(seconds: u64) -> Self {
        Self { started: Instant::now(), limit: Duration::from_secs(seconds.min(MAX_RUN_SECONDS)) }
    }

    pub fn check(&self) -> Result<()> {
        ensure!(self.started.elapsed() <= self.limit, "flow exceeded its {} second budget", self.limit.as_secs());
        Ok(())
    }
}
