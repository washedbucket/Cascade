//! Running a flow: nodes in dependency order, each authorized against the flow's declared capabilities, with outputs
//! passed on and a failing node stopping the run.

use super::{
    Budget, Capability, Comparison, Flow, FlowRun, MAX_OUTPUT_BYTES, Node, NodeRun, capability_for, load, order, render,
};
use crate::config::CascadeConfig;
use crate::network::Policy;
use crate::tools::ToolPolicy;
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

pub struct RunContext<'a> {
    pub workspace: &'a Path,
    pub config: CascadeConfig,
    pub policy: Policy,
    pub tools: ToolPolicy,
    pub values: BTreeMap<String, String>,
    pub budget: Budget,
}

impl<'a> RunContext<'a> {
    pub fn new(workspace: &'a Path, flow: &Flow, input: Option<&str>) -> Result<Self> {
        let config = crate::config::load(workspace)?;
        let policy = crate::network::load(workspace)?;
        let tools = ToolPolicy::for_permission(config.permissions);
        let now = chrono::Utc::now();
        let mut values = BTreeMap::new();
        values.insert("flow.name".to_string(), flow.name.clone());
        values.insert("now.iso".to_string(), now.to_rfc3339());
        values.insert("now.date".to_string(), now.format("%Y-%m-%d").to_string());
        values.insert("input.text".to_string(), input.unwrap_or_default().to_string());
        Ok(Self { workspace, config, policy, tools, values, budget: Budget::new(super::MAX_RUN_SECONDS) })
    }
}

pub fn authorize(kind: &str, context: &RunContext<'_>) -> Result<()> {
    match capability_for(kind)? {
        Capability::WorkspaceRead => {
            ensure!(context.tools.read, "the active permission mode does not allow workspace reads")
        }
        Capability::WorkspaceWrite => ensure!(
            context.tools.write,
            "the active permission mode does not allow workspace writes; use auto-accept-edits or bypass"
        ),
        Capability::ProcessSandbox => {
            ensure!(context.tools.execute, "the active permission mode does not allow process execution; use bypass");
            ensure!(
                crate::security::Sandbox::backend() != crate::security::SandboxBackend::Unavailable,
                "no sandbox backend is available on this platform, so flow shell nodes are refused"
            );
        }
        Capability::NetworkPolicy => ensure!(
            context.policy.mode != crate::network::Mode::Deny,
            "network access is denied by policy; allow the destination domain before running network nodes"
        ),
        Capability::ProviderCall => {
            let provider = crate::api::active(context.workspace)?.context("no active API provider is configured")?;
            ensure!(provider.enabled, "the active provider is disabled");
        }
    }
    Ok(())
}

fn argument(node: &Node, key: &str, context: &RunContext<'_>) -> Result<String> {
    let raw = node.with.get(key).with_context(|| format!("node {} requires the {key} argument", node.id))?;
    render(raw, &context.values)
}

fn optional_argument(node: &Node, key: &str, context: &RunContext<'_>) -> Result<Option<String>> {
    match node.with.get(key) {
        Some(raw) => Ok(Some(render(raw, &context.values)?)),
        None => Ok(None),
    }
}

fn truncate(value: String) -> String {
    if value.len() <= MAX_OUTPUT_BYTES {
        return value;
    }
    let mut cut = MAX_OUTPUT_BYTES;
    while cut > 0 && !value.is_char_boundary(cut) {
        cut -= 1;
    }
    value[..cut].to_string()
}

async fn execute_node(node: &Node, context: &RunContext<'_>) -> Result<BTreeMap<String, String>> {
    let mut output = BTreeMap::new();
    match node.kind.as_str() {
        "http.request" => {
            let url = argument(node, "url", context)?;
            let method = optional_argument(node, "method", context)?.unwrap_or_else(|| "GET".to_string());
            let bearer = node.with.get("auth_env").map(|x| x.trim().to_string());
            if let Some(name) = &bearer {
                crate::api::validate_key_env(name)?;
            }
            let body = match method.to_ascii_uppercase().as_str() {
                "GET" => {
                    let budget = std::sync::Arc::new(crate::network::fetch::Budget::new(1, MAX_OUTPUT_BYTES as u64));
                    let options = crate::network::fetch::FetchOptions::automation(MAX_OUTPUT_BYTES);
                    let fetcher =
                        crate::network::fetch::Fetcher::new(context.workspace, context.policy.clone(), options, budget);
                    fetcher.get(&url).await?.text
                }
                "POST" => {
                    let payload = argument(node, "body", context)?;
                    crate::network::send_json(&context.policy, &url, payload, bearer.as_deref()).await?
                }
                other => bail!("unsupported HTTP method: {other}"),
            };
            output.insert("body".to_string(), truncate(body));
        }
        "llm.ask" => {
            let prompt = argument(node, "prompt", context)?;
            let provider = optional_argument(node, "provider", context)?;
            let model = optional_argument(node, "model", context)?;
            let system = optional_argument(node, "system", context)?;
            let reply = crate::api::ask(
                context.workspace,
                provider.as_deref(),
                model.as_deref(),
                system.as_deref(),
                &[],
                &prompt,
            )
            .await?;
            output.insert("text".to_string(), truncate(reply));
        }
        "file.read" => {
            let path = argument(node, "path", context)?;
            let resolved = crate::tools::workspace_path(context.workspace, &path)?;
            let metadata = std::fs::metadata(&resolved).with_context(|| format!("cannot read {path}"))?;
            ensure!(metadata.is_file(), "{path} is not a regular file");
            ensure!(
                metadata.len() as usize <= MAX_OUTPUT_BYTES,
                "{path} exceeds the {MAX_OUTPUT_BYTES} byte node limit"
            );
            output.insert("text".to_string(), std::fs::read_to_string(&resolved)?);
        }
        "file.write" => {
            let path = argument(node, "path", context)?;
            let content = argument(node, "content", context)?;
            ensure!(content.len() <= MAX_OUTPUT_BYTES, "content exceeds the {MAX_OUTPUT_BYTES} byte node limit");
            let resolved = crate::tools::writable_path(context.workspace, &path)?;
            crate::config::write_atomic(&resolved, content.as_bytes())?;
            output.insert("path".to_string(), resolved.display().to_string());
            output.insert("bytes".to_string(), content.len().to_string());
        }
        "shell.run" => {
            let argv = argument(node, "argv", context)?;
            let argv: Vec<String> = argv.split_whitespace().map(str::to_string).collect();
            ensure!(!argv.is_empty(), "node {} has an empty argv", node.id);
            let (code, stdout, stderr) = crate::tools::execute(context.workspace, &context.tools, &argv).await?;
            ensure!(code == 0, "command exited with code {code}: {}", stderr.trim());
            output.insert("stdout".to_string(), truncate(stdout));
            output.insert("stderr".to_string(), truncate(stderr));
            output.insert("code".to_string(), code.to_string());
        }
        "remote.run" => {
            let host = argument(node, "host", context)?;
            let server = crate::remote::find(context.workspace, &host)?;
            ensure!(server.automation, "the server {host} is not marked for automation; turn that on under /remote");
            let argv: Vec<String> = argument(node, "argv", context)?.split_whitespace().map(str::to_string).collect();
            ensure!(!argv.is_empty(), "node {} has an empty argv", node.id);
            let seconds =
                optional_argument(node, "seconds", context)?.and_then(|s| s.trim().parse().ok()).unwrap_or(300u64);
            let outcome =
                crate::remote::run(context.workspace, &host, &argv, None, seconds.min(crate::remote::MAX_SECONDS))
                    .await?;
            ensure!(
                outcome.code == Some(0),
                "the command on {host} exited with {:?}: {}",
                outcome.code,
                outcome.stderr.trim()
            );
            output.insert("stdout".to_string(), truncate(outcome.stdout));
            output.insert("stderr".to_string(), truncate(outcome.stderr));
            output.insert("code".to_string(), "0".to_string());
        }
        "text.template" => {
            let text = argument(node, "text", context)?;
            output.insert("text".to_string(), truncate(text));
        }
        "logic.if" => {
            let left = argument(node, "left", context)?;
            let right = optional_argument(node, "right", context)?.unwrap_or_default();
            let raw = node.with.get("operator").map(String::as_str).unwrap_or("equals");
            let comparison = Comparison::parse(raw)
                .with_context(|| format!("node {} uses an unsupported operator {raw}", node.id))?;
            let matched = comparison.evaluate(&left, &right);
            output.insert("matched".to_string(), matched.to_string());
            output.insert("value".to_string(), truncate(left));
        }
        "data.set" => {
            for key in node.with.keys() {
                let value = argument(node, key, context)?;
                output.insert(key.clone(), truncate(value));
            }
        }
        "json.extract" => {
            let source = argument(node, "json", context)?;
            let pointer = argument(node, "pointer", context)?;
            let value: serde_json::Value = serde_json::from_str(&source).context("node input is not valid JSON")?;
            let found = value.pointer(&pointer).with_context(|| format!("JSON pointer {pointer} did not match"))?;
            let text = match found {
                serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            output.insert("text".to_string(), truncate(text));
        }
        other => bail!("unsupported node kind: {other}"),
    }
    Ok(output)
}

fn skip_reason(node: &Node, skipped: &HashSet<&str>, decisions: &HashMap<&str, bool>) -> Option<String> {
    for need in &node.needs {
        if skipped.contains(need.as_str()) {
            return Some(format!("node {need} did not run"));
        }
    }
    let selected = node.branch?;
    for need in &node.needs {
        if let Some(decision) = decisions.get(need.as_str())
            && *decision != selected
        {
            return Some(format!("node {need} took the {decision} branch"));
        }
    }
    None
}

pub async fn run(workspace: &Path, flow: &Flow, input: Option<&str>) -> Result<FlowRun> {
    let mut context = RunContext::new(workspace, flow, input)?;
    for node in &flow.nodes {
        authorize(&node.kind, &context).with_context(|| format!("node {} ({})", node.id, node.kind))?;
    }
    let sequence = order(flow)?;
    let started_at = chrono::Utc::now();
    let started = Instant::now();
    let mut runs = Vec::with_capacity(sequence.len());
    let mut ok = true;
    let mut skipped: HashSet<&str> = HashSet::new();
    let mut decisions: HashMap<&str, bool> = HashMap::new();
    for position in sequence {
        let node = &flow.nodes[position];
        if skip_reason(node, &skipped, &decisions).is_some() {
            skipped.insert(node.id.as_str());
            runs.push(NodeRun {
                id: node.id.clone(),
                kind: node.kind.clone(),
                ok: true,
                skipped: true,
                seconds: 0.0,
                output: BTreeMap::new(),
                error: None,
            });
            continue;
        }
        context.budget.check()?;
        let node_started = Instant::now();
        let result = execute_node(node, &context).await;
        let seconds = node_started.elapsed().as_secs_f64();
        match result {
            Ok(output) => {
                if node.kind == "logic.if" {
                    decisions.insert(node.id.as_str(), output.get("matched").map(String::as_str) == Some("true"));
                }
                for (key, value) in &output {
                    context.values.insert(format!("{}.{key}", node.id), value.clone());
                }
                runs.push(NodeRun {
                    id: node.id.clone(),
                    kind: node.kind.clone(),
                    ok: true,
                    skipped: false,
                    seconds,
                    output,
                    error: None,
                });
            }
            Err(error) => {
                runs.push(NodeRun {
                    id: node.id.clone(),
                    kind: node.kind.clone(),
                    ok: false,
                    skipped: false,
                    seconds,
                    output: BTreeMap::new(),
                    error: Some(format!("{error:#}")),
                });
                ok = false;
                break;
            }
        }
    }
    Ok(FlowRun { flow: flow.name.clone(), started_at, seconds: started.elapsed().as_secs_f64(), ok, nodes: runs })
}

pub async fn handle(workspace: &Path, command: super::FlowCommand) -> Result<()> {
    match command {
        super::FlowCommand::List => {
            for (name, loaded) in super::list(workspace) {
                match loaded {
                    Ok(flow) => {
                        println!("{name}\t{:?}\t{} nodes\t{}", flow.trigger.kind, flow.nodes.len(), flow.description)
                    }
                    Err(error) => println!("{name}\tinvalid\t{error:#}"),
                }
            }
        }
        super::FlowCommand::Show { name } => {
            let flow = load(workspace, &name)?;
            println!("{}", serde_json::to_string_pretty(&flow)?);
        }
        super::FlowCommand::Validate { name } => {
            let names: Vec<String> = match name {
                Some(name) => vec![name],
                None => super::list(workspace).into_iter().map(|(name, _)| name).collect(),
            };
            ensure!(!names.is_empty(), "no flows found in {}", super::directory(workspace).display());
            for name in names {
                match load(workspace, &name) {
                    Ok(flow) => println!("{name}\tok\t{:?}", super::capabilities(&flow)),
                    Err(error) => println!("{name}\tinvalid\t{error:#}"),
                }
            }
        }
        super::FlowCommand::Run { name, input, dry_run } => {
            let flow = load(workspace, &name)?;
            if dry_run {
                let context = RunContext::new(workspace, &flow, input.as_deref())?;
                for position in order(&flow)? {
                    let node = &flow.nodes[position];
                    let state = match authorize(&node.kind, &context) {
                        Ok(()) => "allowed".to_string(),
                        Err(error) => format!("blocked: {error:#}"),
                    };
                    println!("{}\t{}\t{state}", node.id, node.kind);
                }
                return Ok(());
            }
            let run = run(workspace, &flow, input.as_deref()).await?;
            super::save_run(workspace, &run)?;
            println!("{}", serde_json::to_string_pretty(&run)?);
            ensure!(run.ok, "flow {name} failed");
        }
        super::FlowCommand::Runs { limit } => {
            for run in super::runs(workspace, limit)? {
                println!(
                    "{}\t{}\t{}\t{:.2}s\t{} nodes",
                    run.started_at.to_rfc3339(),
                    run.flow,
                    if run.ok { "ok" } else { "failed" },
                    run.seconds,
                    run.nodes.len()
                );
            }
        }
        super::FlowCommand::Delete { name } => {
            super::remove(workspace, &name)?;
            println!("{name}	deleted");
        }
        super::FlowCommand::Tick => {
            let now = chrono::Utc::now();
            for name in super::due_flows(workspace, now)? {
                let flow = load(workspace, &name)?;
                let run = run(workspace, &flow, None).await?;
                super::save_run(workspace, &run)?;
                super::mark_ran(workspace, &name, now)?;
                println!("{name}\t{}\t{:.2}s", if run.ok { "ok" } else { "failed" }, run.seconds);
            }
        }
    }
    Ok(())
}
