//! Coding agents on any model Cascade runs or reaches: `cascade start claude` (or codex, opencode, aider, qwen, goose)
//! points the agent at Cascade's local API gateway, which answers in the shape each agent speaks (Anthropic Messages,
//! OpenAI Responses or chat completions), tools included, from a local model or a provider key. The gateway runs
//! inside the command when the desktop app is not already serving it.

use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Agent {
    pub id: &'static str,
    pub name: &'static str,
    /// The command the agent installs.
    pub program: &'static str,
    /// How to install it.
    pub install: &'static str,
    pub docs: &'static str,
}

pub const AGENTS: &[Agent] = &[
    Agent {
        id: "claude",
        name: "Claude Code",
        program: "claude",
        install: "npm install -g @anthropic-ai/claude-code",
        docs: "https://docs.anthropic.com/en/docs/claude-code",
    },
    Agent {
        id: "codex",
        name: "OpenAI Codex",
        program: "codex",
        install: "npm install -g @openai/codex",
        docs: "https://github.com/openai/codex",
    },
    Agent {
        id: "opencode",
        name: "OpenCode",
        program: "opencode",
        install: "npm install -g opencode-ai",
        docs: "https://opencode.ai/docs",
    },
    Agent {
        id: "aider",
        name: "Aider",
        program: "aider",
        install: "python -m pip install aider-install && aider-install",
        docs: "https://aider.chat",
    },
    Agent {
        id: "qwen",
        name: "Qwen Code",
        program: "qwen",
        install: "npm install -g @qwen-code/qwen-code",
        docs: "https://github.com/QwenLM/qwen-code",
    },
    Agent {
        id: "goose",
        name: "Goose",
        program: "goose",
        install: "see block.github.io/goose",
        docs: "https://block.github.io/goose",
    },
];

pub fn find(id: &str) -> Result<&'static Agent> {
    AGENTS.iter().find(|a| a.id == id).with_context(|| {
        format!("unknown agent {id}; pick one of {}", AGENTS.iter().map(|a| a.id).collect::<Vec<_>>().join(", "))
    })
}

/// A program on PATH (with Windows' executable extensions), if installed.
pub fn locate(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".into())
            .split(';')
            .map(|e| e.to_ascii_lowercase())
            .collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&path)
        .find_map(|dir| extensions.iter().map(|e| dir.join(format!("{program}{e}"))).find(|p| p.is_file()))
}

/// The process to start: program, arguments and environment (`None` removes a variable).
#[derive(Debug, Clone, Serialize)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, Option<String>)>,
}

/// How to start `agent` against the gateway at `base` (e.g. `http://127.0.0.1:8686`) with `key` and `model`.
pub fn plan(agent: &Agent, base: &str, key: &str, model: &str) -> Launch {
    let set = |k: &str, v: &str| (k.to_string(), Some(v.to_string()));
    let v1 = format!("{base}/v1");
    let (args, env): (Vec<String>, Vec<(String, Option<String>)>) = match agent.id {
        "claude" => (
            Vec::new(),
            vec![
                set("ANTHROPIC_BASE_URL", base),
                set("ANTHROPIC_AUTH_TOKEN", key),
                ("ANTHROPIC_API_KEY".into(), None),
                set("ANTHROPIC_MODEL", model),
                set("ANTHROPIC_DEFAULT_OPUS_MODEL", model),
                set("ANTHROPIC_DEFAULT_SONNET_MODEL", model),
                set("ANTHROPIC_DEFAULT_HAIKU_MODEL", model),
                set("CLAUDE_CODE_SUBAGENT_MODEL", model),
                set("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
                set("API_TIMEOUT_MS", "600000"),
            ],
        ),
        "codex" => (
            vec![
                "-c".into(),
                "model_provider=\"cascade\"".into(),
                "-c".into(),
                format!(
                    "model_providers.cascade={{ name = \"Cascade\", base_url = \"{v1}\", env_key = \"CASCADE_API_KEY\", wire_api = \"responses\" }}"
                ),
                "-m".into(),
                model.into(),
            ],
            vec![set("CASCADE_API_KEY", key)],
        ),
        "opencode" => {
            let config = serde_json::json!({
                "$schema": "https://opencode.ai/config.json",
                "provider": { "cascade": { "npm": "@ai-sdk/openai-compatible", "name": "Cascade", "options": { "baseURL": v1, "apiKey": "{env:CASCADE_API_KEY}" }, "models": { model: { "name": model } } } },
                "model": format!("cascade/{model}"),
            });
            (Vec::new(), vec![set("CASCADE_API_KEY", key), set("OPENCODE_CONFIG_CONTENT", &config.to_string())])
        }
        "aider" => (
            vec!["--model".into(), format!("openai/{model}"), "--no-show-model-warnings".into()],
            vec![set("OPENAI_API_BASE", &v1), set("OPENAI_API_KEY", key)],
        ),
        "qwen" => {
            (Vec::new(), vec![set("OPENAI_BASE_URL", &v1), set("OPENAI_API_KEY", key), set("OPENAI_MODEL", model)])
        }
        "goose" => (
            vec!["session".into()],
            vec![
                set("GOOSE_PROVIDER", "openai"),
                set("OPENAI_HOST", base),
                set("OPENAI_BASE_PATH", "v1/chat/completions"),
                set("OPENAI_API_KEY", key),
                set("GOOSE_MODEL", model),
            ],
        ),
        _ => (Vec::new(), Vec::new()),
    };
    Launch { program: agent.program.to_string(), args, env }
}

const KEY_ID: &str = "coding-agents-gateway";

/// The gateway key the agents use: kept sealed in the workspace and minted again if it was revoked or deleted.
/// It may use every model (local and providers) and needs no per-app approval, since you start the agents.
pub fn key(workspace: &Path) -> Result<String> {
    if let Some(secret) = crate::api::key(workspace, KEY_ID)? {
        let id = secret.strip_prefix("tk_").and_then(|s| s.split('_').next()).unwrap_or("");
        if crate::gateway::keys(workspace)?.iter().any(|k| k.id == id && !k.revoked) {
            return Ok(secret.to_string());
        }
    }
    let scopes = crate::gateway::Scopes { models: Vec::new(), cloud: true, trusted: true };
    let limits = crate::gateway::Limits { per_minute: 600, ..Default::default() };
    let (_, secret) = crate::gateway::create_key(workspace, "Coding agents", scopes, limits)?;
    crate::api::set_key(workspace, KEY_ID, &secret)?;
    Ok(secret)
}

fn shell_quote(value: &str, windows: bool) -> String {
    if windows { format!("\"{}\"", value.replace('"', "\"\"")) } else { format!("'{}'", value.replace('\'', "'\\''")) }
}

/// A script that sets the environment, changes to `folder` and starts the agent (for opening in a terminal).
pub fn script(launch: &Launch, folder: &Path, windows: bool) -> String {
    let mut out = String::new();
    if windows {
        out.push_str("@echo off\r\n");
        for (k, v) in &launch.env {
            match v {
                Some(v) => out.push_str(&format!("set \"{k}={}\"\r\n", v.replace('"', "\"\""))),
                None => out.push_str(&format!("set \"{k}=\"\r\n")),
            }
        }
        out.push_str(&format!("cd /d {}\r\n", shell_quote(&folder.to_string_lossy(), true)));
        out.push_str(&format!(
            "{} {}\r\n",
            launch.program,
            launch.args.iter().map(|a| shell_quote(a, true)).collect::<Vec<_>>().join(" ")
        ));
    } else {
        out.push_str("#!/bin/sh\n");
        for (k, v) in &launch.env {
            match v {
                Some(v) => out.push_str(&format!("export {k}={}\n", shell_quote(v, false))),
                None => out.push_str(&format!("unset {k}\n")),
            }
        }
        out.push_str(&format!("cd {} || exit 1\n", shell_quote(&folder.to_string_lossy(), false)));
        out.push_str(&format!(
            "exec {} {}\n",
            launch.program,
            launch.args.iter().map(|a| shell_quote(a, false)).collect::<Vec<_>>().join(" ")
        ));
    }
    out
}

/// Whether something already listens on the gateway's port (the desktop app's gateway).
fn port_busy(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        std::time::Duration::from_millis(300),
    )
    .is_ok()
}

/// `cascade start <agent>`: runs the agent in this terminal on `model` (Cascade's default model when empty).
pub async fn start(workspace: &Path, agent: &str, model: Option<String>, port: u16, extra: Vec<String>) -> Result<i32> {
    let agent = find(agent)?;
    if !crate::features::enabled(workspace, "gateway") {
        bail!("the API gateway is turned off; turn on the \"gateway\" feature in Cascade's settings first");
    }
    let program = locate(agent.program)
        .with_context(|| format!("{} is not installed; install it with: {}", agent.name, agent.install))?;
    let model = match model.filter(|m| !m.trim().is_empty()) {
        Some(m) => m,
        None => crate::model::adapter::default_reference(workspace)?,
    };
    let key = key(workspace)?;
    let base = format!("http://127.0.0.1:{port}");
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = if port_busy(port) {
        eprintln!("Using the Cascade gateway already running on port {port}.");
        None
    } else {
        let gateway = crate::gateway::Gateway::new(workspace, port, None);
        Some(tokio::spawn(crate::gateway::serve(gateway, async move {
            let _ = stopped.await;
        })))
    };
    let launch = plan(agent, &base, &key, &model);
    eprintln!("Starting {} on {model} through {base}.", agent.name);
    let mut command = tokio::process::Command::new(&program);
    command.args(&launch.args).args(&extra);
    for (k, v) in &launch.env {
        match v {
            Some(v) => command.env(k, v),
            None => command.env_remove(k),
        };
    }
    let status = command.status().await.with_context(|| format!("could not start {}", program.display()))?;
    let _ = stop.send(());
    if let Some(server) = server {
        let _ = server.await;
    }
    Ok(status.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_point_each_agent_at_the_gateway() {
        let base = "http://127.0.0.1:8686";
        let claude = plan(find("claude").unwrap(), base, "tk_a_b", "local:qwen");
        assert!(claude.env.contains(&("ANTHROPIC_BASE_URL".into(), Some(base.into()))));
        assert!(claude.env.contains(&("ANTHROPIC_API_KEY".into(), None)));
        let codex = plan(find("codex").unwrap(), base, "tk_a_b", "local:qwen");
        assert!(
            codex.args.iter().any(
                |a| a.contains("base_url = \"http://127.0.0.1:8686/v1\"") && a.contains("wire_api = \"responses\"")
            )
        );
        let opencode = plan(find("opencode").unwrap(), base, "k", "m");
        let config: serde_json::Value = serde_json::from_str(
            opencode.env.iter().find(|(k, _)| k == "OPENCODE_CONFIG_CONTENT").unwrap().1.as_deref().unwrap(),
        )
        .unwrap();
        assert_eq!(config["model"], "cascade/m");
        let sh = script(&claude, Path::new("/tmp/it's"), false);
        assert!(
            sh.contains("cd '/tmp/it'\\''s'") && sh.contains("unset ANTHROPIC_API_KEY") && sh.contains("exec claude")
        );
    }
}
