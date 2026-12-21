//! Language servers: after the assistant changes a file, the language server for its type reports its errors and
//! warnings, and they go back to the model in the same result. Servers come from the built-in list below, so a
//! workspace file cannot name a program to run. A server runs inside the Linux command sandbox, because building a
//! project can run its code. Off when `lsp = false` in `.cascade/config.toml`.
//! Current limit: one server is started per change and stopped after the answer; a server kept per workspace would be
//! faster. Current limit: Windows is off, since the Windows sandbox cannot pipe a server's input and output yet.

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// Server name, its command, and the file extensions and language ids it handles.
type Server = (&'static str, &'static [&'static str], &'static [(&'static str, &'static str)]);

const SERVERS: &[Server] = &[
    ("rust-analyzer", &["rust-analyzer"], &[("rs", "rust")]),
    (
        "typescript-language-server",
        &["typescript-language-server", "--stdio"],
        &[("ts", "typescript"), ("tsx", "typescriptreact"), ("js", "javascript"), ("jsx", "javascriptreact")],
    ),
    ("pyright", &["pyright-langserver", "--stdio"], &[("py", "python")]),
    ("gopls", &["gopls"], &[("go", "go")]),
    ("clangd", &["clangd"], &[("c", "c"), ("h", "c"), ("cc", "cpp"), ("cpp", "cpp"), ("hpp", "cpp")]),
];
const MAX_REPORTED: usize = 20;
const MAX_FILE_BYTES: u64 = 1 << 20;
const START_TIMEOUT: Duration = Duration::from_secs(20);
const DIAGNOSTIC_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone)]
pub struct Finding {
    pub line: u64,
    pub column: u64,
    pub severity: u64,
    pub message: String,
}

/// The server and language id for `path`, if the built-in list has one.
fn server_for(path: &str) -> Option<(&'static str, &'static [&'static str], &'static str)> {
    let extension = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    SERVERS.iter().find_map(|(name, command, langs)| {
        langs.iter().find(|(ext, _)| *ext == extension).map(|(_, language)| (*name, *command, *language))
    })
}

/// Diagnostics for `path` (relative to the workspace), or None when no server applies or language servers are off.
pub async fn diagnostics(workspace: &Path, path: &str) -> Result<Option<Vec<Finding>>> {
    if !crate::config::load(workspace).map(|c| c.lsp).unwrap_or(true) {
        return Ok(None);
    }
    let Some((_, command, language)) = server_for(path) else { return Ok(None) };
    if cfg!(not(target_os = "linux")) {
        return Ok(None);
    }
    let file = crate::tools::writable_path(workspace, path)?;
    let meta = std::fs::metadata(&file)?;
    ensure!(meta.len() <= MAX_FILE_BYTES, "{path} is too large for the language server");
    let text = std::fs::read_to_string(&file).with_context(|| format!("{path} could not be read as text"))?;
    let uri = format!("file://{}", file.to_string_lossy().replace(' ', "%20"));
    let root = format!("file://{}", std::fs::canonicalize(workspace)?.to_string_lossy().replace(' ', "%20"));
    let hw = crate::hardware::detect();
    let sandbox = crate::security::Sandbox {
        workspace: workspace.to_path_buf(),
        write: true,
        network: crate::config::NetworkMode::Deny,
        memory_max_bytes: (hw.ram_available_bytes as f64 * 0.55) as u64,
        cpu_quota_percent: (hw.cpu_threads as u32 * 100).max(100),
        pids_max: 256,
    };
    let environment = crate::security::environment::Environment::for_workspace(workspace)?;
    let argv: Vec<String> = command.iter().map(|part| part.to_string()).collect();
    let mut process = sandbox.agent_command(&argv, &environment)?;
    process.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    let mut child = process.spawn().with_context(|| format!("{} is not installed", command[0]))?;
    let mut input = child.stdin.take().context("no input to the language server")?;
    let mut output = BufReader::new(child.stdout.take().context("no output from the language server")?);

    let result = async {
        send(&mut input, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"processId": null, "rootUri": root, "capabilities": {}}})).await?;
        read_until(&mut output, |m| m.get("id") == Some(&json!(1)), START_TIMEOUT).await?;
        send(&mut input, &json!({"jsonrpc": "2.0", "method": "initialized", "params": {}})).await?;
        send(&mut input, &json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument": {"uri": uri, "languageId": language, "version": 1, "text": text}}})).await?;
        let published = read_until(&mut output, |m| m.get("method") == Some(&json!("textDocument/publishDiagnostics")) && m["params"]["uri"] == json!(uri), DIAGNOSTIC_TIMEOUT).await?;
        send(&mut input, &json!({"jsonrpc": "2.0", "id": 2, "method": "shutdown"})).await?;
        Ok::<Value, anyhow::Error>(published)
    }
    .await;
    let _ = child.start_kill();
    let published = result.map_err(|error| anyhow!("{} did not report: {error:#}", command[0]))?;
    let findings = published["params"]["diagnostics"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| Finding {
                    line: item["range"]["start"]["line"].as_u64().unwrap_or(0) + 1,
                    column: item["range"]["start"]["character"].as_u64().unwrap_or(0) + 1,
                    severity: item["severity"].as_u64().unwrap_or(1),
                    message: item["message"].as_str().unwrap_or("").to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(findings))
}

/// The findings as text for the model: errors first, at most `MAX_REPORTED` lines.
pub fn render(path: &str, mut findings: Vec<Finding>) -> String {
    if findings.is_empty() {
        return format!("diagnostics after the change: no errors or warnings in {path}");
    }
    findings.sort_by_key(|f| (f.severity, f.line));
    let total = findings.len();
    let mut out = format!("diagnostics after the change in {path}:");
    for finding in findings.iter().take(MAX_REPORTED) {
        let level = if finding.severity == 1 { "error" } else { "warning" };
        out.push_str(&format!(
            "\n- {path}:{}:{} {level}: {}",
            finding.line,
            finding.column,
            finding.message.lines().next().unwrap_or("")
        ));
    }
    if total > MAX_REPORTED {
        out.push_str(&format!("\n({} more)", total - MAX_REPORTED));
    }
    out
}

async fn send(input: &mut tokio::process::ChildStdin, message: &Value) -> Result<()> {
    let body = message.to_string();
    input.write_all(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await?;
    input.flush().await?;
    Ok(())
}

/// Reads messages from the server until one matches, skipping the others (logs, progress). Times out after `limit`.
async fn read_until<R, F>(output: &mut BufReader<R>, matches: F, limit: Duration) -> Result<Value>
where
    R: tokio::io::AsyncRead + Unpin,
    F: Fn(&Value) -> bool,
{
    tokio::time::timeout(limit, async {
        loop {
            let message = read_message(output).await?;
            if matches(&message) {
                return Ok::<Value, anyhow::Error>(message);
            }
        }
    })
    .await
    .map_err(|_| anyhow!("no answer within {} seconds", limit.as_secs()))?
}

async fn read_message<R: tokio::io::AsyncRead + Unpin>(output: &mut BufReader<R>) -> Result<Value> {
    let mut length: Option<usize> = None;
    loop {
        let mut line = String::new();
        if output.read_line(&mut line).await? == 0 {
            bail!("the language server closed its output");
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("Content-Length:") {
            length = Some(value.trim().parse().context("bad Content-Length")?);
        }
    }
    let length = length.context("message without Content-Length")?;
    ensure!(length <= 16 << 20, "a language server message is too large");
    let mut body = vec![0u8; length];
    output.read_exact(&mut body).await?;
    Ok(serde_json::from_slice(&body)?)
}
