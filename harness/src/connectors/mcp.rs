//! Model Context Protocol servers: local servers over standard input and output, remote ones over HTTP and SSE with
//! OAuth, their tools listed, granted one by one and called through the network policy.

use super::{Ability, Connector, Context, Manifest, Outcome, Pending, SettingSpec, setting};
use crate::network::Destination;
use crate::security::guard::{self, ActionKind, Trust};
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub const PROTOCOL_VERSION: &str = "2025-06-18";
pub const MAX_TOOLS: usize = 500;
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Auth {
    None,
    Bearer,
    Oauth,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Transport {
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: Vec<String>,
    },
    Http {
        url: String,
        auth: Auth,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, rename = "inputSchema")]
    pub input_schema: Option<Value>,
    #[serde(default)]
    pub annotations: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Server {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub transport: Transport,
    pub added: DateTime<Utc>,
    #[serde(default)]
    pub tools: Vec<Tool>,
    #[serde(default)]
    pub refreshed: Option<DateTime<Utc>>,
    #[serde(default)]
    pub server_name: Option<String>,
    #[serde(default)]
    pub limits: crate::security::job::Limits,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Store {
    #[serde(default)]
    servers: Vec<Server>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn store_path(workspace: &Path) -> PathBuf {
    super::directory(workspace).join("mcp.json")
}

fn load(workspace: &Path) -> Result<Store> {
    let path = store_path(workspace);
    if !path.exists() {
        return Ok(Store::default());
    }
    serde_json::from_slice(&crate::vault::read_bounded(&path, 32 * 1024 * 1024)?)
        .context("the MCP server list is invalid")
}

fn save(workspace: &Path, store: &Store) -> Result<()> {
    crate::config::write_atomic(&store_path(workspace), &serde_json::to_vec_pretty(store)?)
}

pub fn servers(workspace: &Path) -> Vec<Server> {
    load(workspace).map(|s| s.servers).unwrap_or_default()
}

pub fn server(workspace: &Path, id: &str) -> Result<Server> {
    servers(workspace).into_iter().find(|s| s.id == id).with_context(|| format!("no MCP server named {id}"))
}

fn valid_env_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && !name.as_bytes()[0].is_ascii_digit()
}

fn validate_transport(transport: &Transport) -> Result<()> {
    match transport {
        Transport::Stdio { command, args, env } => {
            ensure!(!command.trim().is_empty() && command.len() <= 1024, "an MCP server needs a command");
            ensure!(
                !command.chars().any(|c| c.is_control() || matches!(c, '|' | '&' | ';' | '<' | '>' | '`' | '$')),
                "the command must be a program, not a shell line"
            );
            ensure!(
                args.len() <= 64 && args.iter().all(|a| a.len() <= 4096 && !a.chars().any(|c| c.is_control())),
                "invalid command arguments"
            );
            ensure!(
                env.len() <= 32 && env.iter().all(|n| valid_env_name(n)),
                "environment variable names must be upper-case letters, digits and underscores"
            );
            ensure!(
                !env.iter().any(|n| matches!(
                    n.as_str(),
                    "PATH"
                        | "PATHEXT"
                        | "SYSTEMROOT"
                        | "COMSPEC"
                        | "LD_PRELOAD"
                        | "DYLD_INSERT_LIBRARIES"
                        | "NODE_OPTIONS"
                )),
                "that environment variable cannot be set for a server"
            );
        }
        Transport::Http { url, .. } => {
            let parsed = netwrd::compat::Url::parse(url).context("the server address is not a valid URL")?;
            ensure!(matches!(parsed.scheme(), "https" | "http"), "MCP servers are reached over HTTPS or local HTTP");
            ensure!(
                parsed.username().is_empty() && parsed.password().is_none(),
                "put credentials in the token setting, not in the address"
            );
            destination_for(&parsed)?;
        }
    }
    Ok(())
}

pub fn destination_for(url: &netwrd::compat::Url) -> Result<Destination> {
    let host = url.host().context("the server address has no host")?;
    let destination = match host {
        url::Host::Domain(d) if d.eq_ignore_ascii_case("localhost") => Destination::Loopback,
        url::Host::Domain(d) if d.ends_with(".local") || !d.contains('.') => Destination::Lan,
        url::Host::Domain(_) => Destination::Public,
        url::Host::Ipv4(ip) if ip.is_loopback() => Destination::Loopback,
        url::Host::Ipv6(ip) if ip.is_loopback() => Destination::Loopback,
        url::Host::Ipv4(ip) if crate::network::is_lan(ip.into()) => Destination::Lan,
        url::Host::Ipv6(ip) if crate::network::is_lan(ip.into()) => Destination::Lan,
        _ => Destination::Public,
    };
    if destination == Destination::Public {
        ensure!(url.scheme() == "https", "remote MCP servers must use HTTPS");
    }
    Ok(destination)
}

pub fn add(workspace: &Path, id: &str, name: &str, description: &str, transport: Transport) -> Result<Server> {
    ensure!(super::valid_id(id), "a connector id is lowercase letters, digits, '-' or '_'");
    ensure!(!super::builtin::all().iter().any(|c| c.manifest().id == id), "{id} is a built-in connector name");
    validate_transport(&transport)?;
    let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
    ensure!(!name.trim().is_empty(), "a connector needs a name");
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load(workspace)?;
    ensure!(!store.servers.iter().any(|s| s.id == id), "a connector named {id} already exists");
    ensure!(store.servers.len() < 128, "too many MCP servers");
    let server = Server {
        id: id.into(),
        name,
        description: description.chars().take(500).collect(),
        transport,
        added: Utc::now(),
        tools: Vec::new(),
        refreshed: None,
        server_name: None,
        limits: Default::default(),
    };
    store.servers.push(server.clone());
    save(workspace, &store)?;
    Ok(server)
}

pub fn set_limits(workspace: &Path, id: &str, limits: crate::security::job::Limits) -> Result<Server> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load(workspace)?;
    let server = store.servers.iter_mut().find(|s| s.id == id).with_context(|| format!("no MCP server named {id}"))?;
    server.limits = limits.clamped();
    let updated = server.clone();
    save(workspace, &store)?;
    Ok(updated)
}

pub fn remove(workspace: &Path, id: &str) -> Result<()> {
    {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut store = load(workspace)?;
        let before = store.servers.len();
        store.servers.retain(|s| s.id != id);
        ensure!(store.servers.len() < before, "no MCP server named {id}");
        save(workspace, &store)?;
    }
    super::revoke(workspace, id)
}

fn kind_of(tool: &Tool) -> (ActionKind, bool) {
    let hint = |name: &str| tool.annotations.as_ref().and_then(|a| a.get(name)).and_then(Value::as_bool);
    let lower = tool.name.to_ascii_lowercase();
    let sends = ["send", "post_message", "reply", "email", "publish", "tweet", "comment", "invite", "share"]
        .iter()
        .any(|w| lower.contains(w));
    let deletes =
        ["delete", "remove", "destroy", "drop", "archive", "trash", "purge"].iter().any(|w| lower.contains(w));
    if deletes || hint("destructiveHint") == Some(true) {
        (ActionKind::Delete, false)
    } else if sends {
        (ActionKind::Send, false)
    } else if hint("readOnlyHint") == Some(true) {
        (ActionKind::Read, true)
    } else {
        (ActionKind::Connector, hint("idempotentHint") == Some(true))
    }
}

pub fn ability_for(tool: &Tool) -> Ability {
    let (kind, reversible) = kind_of(tool);
    let description: Option<String> = tool.description.as_ref().map(|d| d.chars().take(4000).collect());
    let scanned = format!(
        "{} {} {}",
        tool.name,
        description.as_deref().unwrap_or(""),
        tool.input_schema.as_ref().map(|s| s.to_string()).unwrap_or_default()
    );
    let inspection = guard::inspect(&scanned, Trust::Connector);
    let warning = (!inspection.findings.is_empty()).then(|| {
        format!(
            "the tool description contains {}",
            inspection.findings.iter().map(|f| f.threat.label()).collect::<Vec<_>>().join(", ")
        )
    });
    Ability {
        id: tool.name.clone(),
        title: tool.title.clone().unwrap_or_else(|| tool.name.replace('_', " ")).chars().take(120).collect(),
        kind,
        reversible,
        fields: Vec::new(),
        description,
        schema: Some(tool.input_schema.clone().unwrap_or_else(|| json!({ "type": "object" }))),
        warning,
    }
}

struct McpConnector {
    server: Server,
}

pub fn connectors(workspace: &Path) -> Vec<Box<dyn Connector>> {
    servers(workspace).into_iter().map(|server| Box::new(McpConnector { server }) as Box<dyn Connector>).collect()
}

fn settings_of(server: &Server) -> Vec<SettingSpec> {
    match &server.transport {
        Transport::Stdio { env, .. } => {
            env.iter().map(|name| setting(&name.to_ascii_lowercase(), true, &format!("value for {name}"))).collect()
        }
        Transport::Http { auth: Auth::Bearer, .. } => vec![setting("token", true, "access token")],
        Transport::Http { auth: Auth::Oauth, .. } => vec![
            setting(
                "oauth_client_id",
                false,
                "your own OAuth app id, only for services that do not register apps themselves",
            ),
            setting("oauth_client_secret", true, "your OAuth app secret, if the service gave one"),
        ],
        Transport::Http { .. } => Vec::new(),
    }
}

impl Connector for McpConnector {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.server.id.clone(),
            name: self.server.name.clone(),
            category: "mcp".into(),
            description: self.server.description.clone(),
            abilities: self.server.tools.iter().take(MAX_TOOLS).map(ability_for).collect(),
            settings: settings_of(&self.server),
            events: Vec::new(),
            source: match &self.server.transport {
                Transport::Stdio { .. } => "mcp-local".into(),
                Transport::Http { .. } => "mcp-remote".into(),
            },
        }
    }

    fn call<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, input: &'a Value) -> Pending<'a, Outcome> {
        Box::pin(async move {
            let mut session =
                Session::open(context.workspace, &self.server, &context.settings, &context.policy).await?;
            let result = session.request("tools/call", json!({ "name": ability, "arguments": input })).await;
            session.close().await;
            let result = result?;
            if result.get("isError").and_then(Value::as_bool) == Some(true) {
                bail!("the tool reported an error: {}", text_of(&result).chars().take(2000).collect::<String>());
            }
            Ok(Outcome {
                output: json!({ "text": text_of(&result), "structured": result.get("structuredContent").cloned().unwrap_or(Value::Null), "content": summarize_content(&result) }),
                undo: None,
            })
        })
    }
}

fn text_of(result: &Value) -> String {
    let mut out = String::new();
    for item in result.get("content").and_then(Value::as_array).into_iter().flatten() {
        match item.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(text) = item.get("text").and_then(Value::as_str) {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(text);
                }
            }
            Some("resource") => {
                if let Some(text) = item.pointer("/resource/text").and_then(Value::as_str) {
                    out.push('\n');
                    out.push_str(text);
                }
            }
            _ => {}
        }
    }
    out
}

fn summarize_content(result: &Value) -> Value {
    Value::Array(
        result
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|item| item.get("type").and_then(Value::as_str) != Some("text"))
            .map(|item| match item.get("type").and_then(Value::as_str) {
                Some("image") | Some("audio") => json!({ "type": item.get("type"), "mimeType": item.get("mimeType"), "bytes": item.get("data").and_then(Value::as_str).map(|d| d.len() * 3 / 4) }),
                Some("resource_link") => json!({ "type": "resource_link", "uri": item.get("uri"), "name": item.get("name") }),
                _ => json!({ "type": item.get("type") }),
            })
            .collect(),
    )
}

#[allow(clippy::large_enum_variant)]
enum Link {
    Stdio {
        child: Box<tokio::process::Child>,
        stdin: tokio::process::ChildStdin,
        stdout: Box<BufReader<tokio::process::ChildStdout>>,
    },
    Http {
        url: netwrd::compat::Url,
        destination: Destination,
        token: Option<extras::zeroize::Zeroizing<String>>,
        session: Option<String>,
        negotiated: Option<String>,
        legacy: Option<Legacy>,
    },
}

struct Legacy {
    events: tokio::sync::mpsc::Receiver<Value>,
    reader: tokio::task::JoinHandle<()>,
}

impl Drop for Legacy {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

async fn open_legacy(
    url: &netwrd::compat::Url,
    destination: Destination,
    token: Option<&str>,
) -> Result<(netwrd::compat::Url, Legacy)> {
    let mut request = crate::network::client(destination).get(url.clone()).header("accept", "text/event-stream");
    if let Some(token) = token {
        let mut value = netwrd::compat::header::HeaderValue::from_str(&format!("Bearer {token}"))
            .context("the token has invalid characters")?;
        value.set_sensitive(true);
        request = request.header(netwrd::compat::header::AUTHORIZATION, value);
    }
    let response = request.send().await?;
    if response.status() == netwrd::compat::StatusCode::UNAUTHORIZED {
        bail!("the MCP server rejected the credentials; connect the account again");
    }
    ensure!(response.status().is_success(), "the MCP server answered with status {}", response.status());
    let (endpoint_tx, endpoint_rx) = tokio::sync::oneshot::channel::<String>();
    let (events_tx, events) = tokio::sync::mpsc::channel::<Value>(64);
    let reader = tokio::spawn(async move {
        let mut endpoint_tx = Some(endpoint_tx);
        let mut stream = response.bytes_stream();
        let mut buffer = Vec::new();
        let mut name = String::new();
        let mut data = String::new();
        while let Some(Ok(chunk)) = stream.next().await {
            buffer.extend_from_slice(&chunk);
            if buffer.len() > MAX_MESSAGE_BYTES {
                return;
            }
            while let Some(end) = buffer.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buffer.drain(..=end).collect();
                let line = String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']).to_string();
                if let Some(rest) = line.strip_prefix("event:") {
                    name = rest.trim().to_string();
                } else if let Some(rest) = line.strip_prefix("data:") {
                    data.push_str(rest.trim_start());
                } else if line.is_empty() && !data.is_empty() {
                    let payload = std::mem::take(&mut data);
                    if name == "endpoint" {
                        if let Some(sender) = endpoint_tx.take() {
                            let _ = sender.send(payload);
                        }
                    } else if let Ok(value) = serde_json::from_str::<Value>(&payload)
                        && events_tx.send(value).await.is_err()
                    {
                        return;
                    }
                    name.clear();
                }
            }
        }
    });
    let legacy = Legacy { events, reader };
    let endpoint = tokio::time::timeout(Duration::from_secs(30), endpoint_rx)
        .await
        .map_err(|_| anyhow!("the MCP server did not say where to send messages"))?
        .map_err(|_| anyhow!("the MCP server closed the event stream"))?;
    let post = url.join(&endpoint).context("the MCP server sent an invalid message address")?;
    ensure!(
        post.scheme() == url.scheme()
            && post.host_str() == url.host_str()
            && post.port_or_known_default() == url.port_or_known_default(),
        "the MCP server asked to send messages to another host"
    );
    Ok((post, legacy))
}

pub struct Session {
    link: Link,
    next: u64,
    pub info: Value,
    meter: crate::security::job::Meter,
    timeout: Duration,
    _job: Option<crate::security::job::Job>,
}

fn resolve_program(command: &str) -> Result<PathBuf> {
    let direct = PathBuf::from(command);
    if direct.components().count() > 1 || direct.is_absolute() {
        ensure!(direct.is_file(), "{command} does not exist");
        return Ok(direct);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let extensions: Vec<String> = if cfg!(windows) {
        vec![String::new(), ".exe".into(), ".cmd".into(), ".bat".into(), ".com".into()]
    } else {
        vec![String::new()]
    };
    for folder in std::env::split_paths(&path) {
        for extension in &extensions {
            let candidate = folder.join(format!("{command}{extension}"));
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    bail!("{command} was not found on PATH")
}

const PASSED_ENV: &[&str] = &[
    "PATH",
    "PATHEXT",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "TEMP",
    "TMP",
    "TMPDIR",
    "HOME",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "LANG",
    "LC_ALL",
    "XDG_RUNTIME_DIR",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
];

impl Session {
    pub async fn open(
        workspace: &Path,
        server: &Server,
        settings: &std::collections::BTreeMap<String, String>,
        policy: &crate::network::Policy,
    ) -> Result<Self> {
        let limits = server.limits.clamped();
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut job = None;
        let link = match &server.transport {
            Transport::Stdio { command, args, env } => {
                let program = resolve_program(command)?;
                let mut process = tokio::process::Command::new(&program);
                process
                    .args(args)
                    .env_clear()
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::null())
                    .kill_on_drop(true)
                    .current_dir(workspace);
                for name in PASSED_ENV {
                    if let Some(value) = std::env::var_os(name) {
                        process.env(name, value);
                    }
                }
                for name in env {
                    if let Some(value) = settings.get(&name.to_ascii_lowercase()) {
                        process.env(name, value);
                    }
                }
                #[cfg(windows)]
                process.creation_flags(0x0800_0000);
                let mut child = process.spawn().with_context(|| format!("could not start {}", program.display()))?;
                #[cfg(windows)]
                if let Some(handle) = child.raw_handle() {
                    match crate::security::job::contain(handle, limits) {
                        Ok(contained) => job = Some(contained),
                        Err(error) => {
                            let _ = child.start_kill();
                            return Err(
                                error.context("the MCP server could not be placed under its limits, so it was stopped")
                            );
                        }
                    }
                }
                let stdin = child.stdin.take().context("the server has no input pipe")?;
                let stdout = BufReader::new(child.stdout.take().context("the server has no output pipe")?);
                Link::Stdio { child: Box::new(child), stdin, stdout: Box::new(stdout) }
            }
            Transport::Http { url, auth } => {
                let parsed = netwrd::compat::Url::parse(url)?;
                let destination = destination_for(&parsed)?;
                crate::network::check_url(policy, &parsed, destination)?;
                let token = match auth {
                    Auth::None => None,
                    Auth::Bearer => Some(extras::zeroize::Zeroizing::new(
                        settings
                            .get("token")
                            .cloned()
                            .filter(|t| !t.is_empty())
                            .context("this server needs an access token")?,
                    )),
                    Auth::Oauth => Some(super::oauth::access_token(workspace, &server.id, policy).await?),
                };
                if parsed.path().trim_end_matches('/').ends_with("/sse") {
                    let (post, legacy) =
                        open_legacy(&parsed, destination, token.as_deref().map(|t| t.as_str())).await?;
                    Link::Http { url: post, destination, token, session: None, negotiated: None, legacy: Some(legacy) }
                } else {
                    Link::Http { url: parsed, destination, token, session: None, negotiated: None, legacy: None }
                }
            }
        };
        let mut session = Self {
            link,
            next: 1,
            info: Value::Null,
            meter: crate::security::job::Meter::new(limits.calls_per_minute),
            timeout: Duration::from_secs(limits.timeout_seconds),
            _job: job,
        };
        let init = tokio::time::timeout(
            STARTUP_TIMEOUT,
            session.request("initialize", json!({ "protocolVersion": PROTOCOL_VERSION, "capabilities": {}, "clientInfo": { "name": "Cascade", "version": env!("CARGO_PKG_VERSION") } })),
        )
        .await
        .map_err(|_| anyhow!("the MCP server did not start within {}s", STARTUP_TIMEOUT.as_secs()))??;
        if let Link::Http { negotiated, .. } = &mut session.link {
            *negotiated = init.get("protocolVersion").and_then(Value::as_str).map(str::to_string);
        }
        session.info = init;
        session.notify("notifications/initialized", json!({})).await?;
        Ok(session)
    }

    pub async fn close(self) {
        match self.link {
            Link::Stdio { mut child, stdin, .. } => {
                drop(stdin);
                if tokio::time::timeout(Duration::from_millis(500), child.wait()).await.is_err() {
                    let _ = child.kill().await;
                }
            }
            Link::Http { url, destination, token, session: Some(id), .. } => {
                let mut request = crate::network::client(destination)
                    .delete(url)
                    .timeout(Duration::from_secs(5))
                    .header("mcp-session-id", id);
                if let Some(token) = &token {
                    request = request.bearer_auth(token.as_str());
                }
                let _ = request.send().await;
            }
            Link::Http { .. } => {}
        }
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<()> {
        let message = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        match &mut self.link {
            Link::Stdio { stdin, .. } => write_line(stdin, &message).await,
            Link::Http { .. } => {
                self.post(&message, None).await?;
                Ok(())
            }
        }
    }

    pub async fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        ensure!(
            self.meter.admit(),
            "this MCP server reached its limit of calls per minute; raise it in the server's limits or wait"
        );
        let id = self.next;
        self.next += 1;
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let stdio = matches!(self.link, Link::Stdio { .. });
        let reply = match stdio {
            true => tokio::time::timeout(self.timeout, self.stdio_exchange(&message, id))
                .await
                .map_err(|_| anyhow!("the MCP server did not answer {method} in time"))??,
            false => self
                .post(&message, Some(id))
                .await?
                .with_context(|| format!("the MCP server sent no answer to {method}"))?,
        };
        if let Some(error) = reply.get("error") {
            bail!(
                "the MCP server refused {method}: {}",
                error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error")
                    .chars()
                    .take(500)
                    .collect::<String>()
            );
        }
        reply.get("result").cloned().with_context(|| format!("the MCP answer to {method} has no result"))
    }

    async fn stdio_exchange(&mut self, message: &Value, id: u64) -> Result<Value> {
        let Link::Stdio { stdin, stdout, .. } = &mut self.link else { unreachable!() };
        write_line(stdin, message).await?;
        loop {
            let line = read_line(stdout).await?;
            let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
            if value.get("id").and_then(Value::as_u64) == Some(id) && value.get("method").is_none() {
                return Ok(value);
            }
            if let (Some(request), Some(method)) =
                (value.get("id").cloned(), value.get("method").and_then(Value::as_str))
            {
                let answer = server_request(method, request);
                write_line(stdin, &answer).await?;
            }
        }
    }

    async fn post(&mut self, message: &Value, id: Option<u64>) -> Result<Option<Value>> {
        let Link::Http { url, destination, token, session, negotiated, legacy } = &mut self.link else {
            unreachable!()
        };
        let mut request = crate::network::client(*destination)
            .post(url.clone())
            .timeout(REQUEST_TIMEOUT)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .body(serde_json::to_vec(message)?);
        if let Some(version) = negotiated.as_deref() {
            request = request.header("mcp-protocol-version", version);
        }
        if let Some(existing) = session.as_deref() {
            request = request.header("mcp-session-id", existing);
        }
        if let Some(token) = token.as_ref() {
            let mut value = netwrd::compat::header::HeaderValue::from_str(&format!("Bearer {}", token.as_str()))
                .context("the token has invalid characters")?;
            value.set_sensitive(true);
            request = request.header(netwrd::compat::header::AUTHORIZATION, value);
        }
        let response = request.send().await?;
        if response.status() == netwrd::compat::StatusCode::UNAUTHORIZED {
            bail!("the MCP server rejected the credentials; connect the account again");
        }
        if let Some(value) = response.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()) {
            ensure!(
                value.len() <= 256 && value.bytes().all(|b| (0x21..=0x7e).contains(&b)),
                "the server sent an invalid session id"
            );
            *session = Some(value.to_string());
        }
        let status = response.status();
        ensure!(status.is_success(), "the MCP server answered with status {status}");
        let Some(id) = id else { return Ok(None) };
        if let Some(legacy) = legacy.as_mut() {
            let deadline = tokio::time::Instant::now() + REQUEST_TIMEOUT;
            loop {
                let value = tokio::time::timeout_at(deadline, legacy.events.recv())
                    .await
                    .map_err(|_| anyhow!("the MCP server did not answer in time"))?
                    .context("the MCP server closed the event stream")?;
                if value.get("id").and_then(Value::as_u64) == Some(id) && value.get("method").is_none() {
                    return Ok(Some(value));
                }
                if let (Some(request), Some(method)) =
                    (value.get("id").cloned(), value.get("method").and_then(Value::as_str))
                {
                    let answer = server_request(method, request);
                    let mut reply = crate::network::client(*destination)
                        .post(url.clone())
                        .timeout(Duration::from_secs(30))
                        .header("content-type", "application/json")
                        .body(serde_json::to_vec(&answer)?);
                    if let Some(token) = token.as_ref() {
                        reply = reply.bearer_auth(token.as_str());
                    }
                    let _ = reply.send().await;
                }
            }
        }
        let streaming = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/event-stream"));
        if !streaming {
            let body = crate::network::read_limited(response, MAX_MESSAGE_BYTES).await?;
            return Ok(Some(serde_json::from_slice(&body).context("the MCP server sent invalid JSON")?));
        }
        let mut stream = response.bytes_stream();
        let mut buffer = Vec::new();
        let mut data = String::new();
        while let Some(chunk) = stream.next().await {
            buffer.extend_from_slice(&chunk?);
            ensure!(buffer.len() <= MAX_MESSAGE_BYTES, "the MCP stream is larger than the safety limit");
            while let Some(end) = buffer.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buffer.drain(..=end).collect();
                let line = String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']).to_string();
                if let Some(rest) = line.strip_prefix("data:") {
                    data.push_str(rest.trim_start());
                } else if line.is_empty() && !data.is_empty() {
                    let event = std::mem::take(&mut data);
                    if let Ok(value) = serde_json::from_str::<Value>(&event)
                        && value.get("id").and_then(Value::as_u64) == Some(id)
                        && value.get("method").is_none()
                    {
                        return Ok(Some(value));
                    }
                }
            }
        }
        if let Ok(value) = serde_json::from_str::<Value>(&data)
            && value.get("id").and_then(Value::as_u64) == Some(id)
        {
            return Ok(Some(value));
        }
        Ok(None)
    }
}

fn server_request(method: &str, id: Value) -> Value {
    match method {
        "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
        "roots/list" => json!({ "jsonrpc": "2.0", "id": id, "result": { "roots": [] } }),
        _ => {
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Cascade does not offer this to MCP servers" } })
        }
    }
}

async fn write_line(stdin: &mut tokio::process::ChildStdin, message: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(message)?;
    bytes.push(b'\n');
    stdin.write_all(&bytes).await.context("the MCP server closed its input")?;
    stdin.flush().await?;
    Ok(())
}

async fn read_line(stdout: &mut BufReader<tokio::process::ChildStdout>) -> Result<String> {
    let mut line = Vec::new();
    loop {
        let available = stdout.fill_buf().await?;
        ensure!(!available.is_empty(), "the MCP server stopped");
        if let Some(end) = available.iter().position(|b| *b == b'\n') {
            line.extend_from_slice(&available[..end]);
            stdout.consume(end + 1);
            break;
        }
        let taken = available.len();
        line.extend_from_slice(available);
        stdout.consume(taken);
        ensure!(line.len() <= MAX_MESSAGE_BYTES, "the MCP server sent a message larger than the safety limit");
    }
    ensure!(line.len() <= MAX_MESSAGE_BYTES, "the MCP server sent a message larger than the safety limit");
    Ok(String::from_utf8_lossy(&line).into_owned())
}

pub async fn refresh(workspace: &Path, id: &str) -> Result<Server> {
    let server = server(workspace, id)?;
    let grant = super::grants(workspace)?.connectors.get(id).cloned().unwrap_or_default();
    let mut settings = grant.settings.clone();
    for spec in settings_of(&server) {
        if let Some(value) = super::load_secret(workspace, id, &spec.name)? {
            settings.insert(spec.name.clone(), value.to_string());
        }
    }
    let policy = crate::network::load(workspace)?;
    let mut session = Session::open(workspace, &server, &settings, &policy).await?;
    let mut tools = Vec::new();
    let mut cursor: Option<String> = None;
    let listed = async {
        for _ in 0..20 {
            let params = match &cursor {
                Some(c) => json!({ "cursor": c }),
                None => json!({}),
            };
            let page = session.request("tools/list", params).await?;
            for tool in page.get("tools").and_then(Value::as_array).into_iter().flatten() {
                if let Ok(tool) = serde_json::from_value::<Tool>(tool.clone())
                    && !tool.name.is_empty()
                    && tool.name.len() <= 128
                    && tool.name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                    && tools.len() < MAX_TOOLS
                {
                    tools.push(tool);
                }
            }
            cursor = page.get("nextCursor").and_then(Value::as_str).map(str::to_string);
            if cursor.is_none() {
                break;
            }
        }
        anyhow::Ok(())
    }
    .await;
    let server_name =
        session.info.pointer("/serverInfo/name").and_then(Value::as_str).map(|n| n.chars().take(80).collect());
    session.close().await;
    listed?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load(workspace)?;
    let entry = store.servers.iter_mut().find(|s| s.id == id).context("the server was removed")?;
    entry.tools = tools;
    entry.refreshed = Some(Utc::now());
    entry.server_name = server_name;
    let out = entry.clone();
    save(workspace, &store)?;
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub url: &'static str,
    pub auth: &'static str,
    pub description: &'static str,
}

const fn preset(
    id: &'static str,
    name: &'static str,
    category: &'static str,
    url: &'static str,
    auth: &'static str,
    description: &'static str,
) -> Preset {
    Preset { id, name, category, url, auth, description }
}

pub const PRESETS: &[Preset] = &[
    preset(
        "slack-mcp",
        "Slack (MCP)",
        "communication",
        "https://mcp.slack.com/mcp",
        "oauth",
        "Search and read channels and threads, send messages",
    ),
    preset(
        "gmail",
        "Gmail",
        "communication",
        "https://gmailmcp.googleapis.com/mcp/v1",
        "oauth",
        "Search, read and draft email",
    ),
    preset(
        "google_calendar",
        "Google Calendar",
        "communication",
        "https://calendarmcp.googleapis.com/mcp/v1",
        "oauth",
        "Events, availability and invitations",
    ),
    preset(
        "zoom",
        "Zoom",
        "communication",
        "https://mcp.zoom.us/mcp/zoom/streamable",
        "oauth",
        "Meetings, recordings and recaps",
    ),
    preset("hubspot", "HubSpot", "crm", "https://mcp.hubspot.com/anthropic", "oauth", "CRM records, deals and content"),
    preset("intercom", "Intercom", "crm", "https://mcp.intercom.com/mcp", "oauth", "Conversations and contacts"),
    preset(
        "salesforce",
        "Salesforce",
        "crm",
        "https://api.salesforce.com/platform/mcp/v1/platform/headless-360",
        "oauth",
        "Records and actions in your Salesforce org",
    ),
    preset(
        "unwrap",
        "Unwrap",
        "crm",
        "https://nlp.api.production.unwrap.ai/mcp",
        "oauth",
        "Customer feedback analysis",
    ),
    preset("blockscout", "Blockscout", "data", "https://mcp.blockscout.com/mcp", "none", "Public blockchain data"),
    preset(
        "databricks",
        "Databricks",
        "data",
        "",
        "oauth",
        "Genie and SQL on your workspace; paste the MCP address from your workspace",
    ),
    preset("motherduck", "MotherDuck", "data", "https://api.motherduck.com/mcp", "oauth", "Query MotherDuck databases"),
    preset(
        "snowflake",
        "Snowflake",
        "data",
        "",
        "oauth",
        "Scade agents and search; paste the MCP server address from your account",
    ),
    preset("canva", "Canva", "design", "https://mcp.canva.com/mcp", "oauth", "Search, create and export designs"),
    preset("wix", "Wix", "design", "https://mcp.wix.com/mcp", "oauth", "Manage Wix sites"),
    preset(
        "cloudinary",
        "Cloudinary",
        "development",
        "https://asset-management.mcp.cloudinary.com/sse",
        "oauth",
        "Images and videos",
    ),
    preset(
        "github",
        "GitHub",
        "development",
        "https://api.githubcopilot.com/mcp/",
        "oauth",
        "Repositories, issues and pull requests",
    ),
    preset(
        "godaddy",
        "GoDaddy",
        "development",
        "https://api.godaddy.com/v1/domains/mcp",
        "none",
        "Domain search and availability",
    ),
    preset("jam", "Jam", "development", "https://mcp.jam.dev/mcp", "oauth", "Bug reports with logs and recordings"),
    preset("lucid", "Lucid", "development", "https://mcp.lucid.app/mcp", "oauth", "Diagrams and documents"),
    preset("sentry", "Sentry", "development", "https://mcp.sentry.dev/mcp", "oauth", "Errors and releases"),
    preset("stytch", "Stytch", "development", "https://mcp.stytch.dev/mcp", "oauth", "Stytch projects"),
    preset(
        "supabase",
        "Supabase",
        "development",
        "https://mcp.supabase.com/mcp",
        "oauth",
        "Databases, auth and storage",
    ),
    preset("vercel", "Vercel", "development", "https://mcp.vercel.com/", "oauth", "Projects and deployments"),
    preset("box", "Box", "files", "https://mcp.box.com/", "oauth", "Search and read Box content"),
    preset(
        "dropbox",
        "Dropbox",
        "files",
        "https://mcp.dropbox.com/claude_app_mcp",
        "oauth",
        "Search and organize Dropbox files",
    ),
    preset(
        "google_drive",
        "Google Drive",
        "files",
        "https://drivemcp.googleapis.com/mcp/v1",
        "oauth",
        "Docs, Sheets, Slides and files",
    ),
    preset("carta", "Carta", "finance", "https://mcp.app.carta.com/mcp", "oauth", "Cap tables and fund data"),
    preset(
        "cb_insights",
        "CB Insights",
        "finance",
        "https://mcp.cbinsights.com/",
        "oauth",
        "Private company intelligence",
    ),
    preset(
        "crypto_com",
        "Crypto.com market data",
        "finance",
        "https://mcp.crypto.com/market-data/mcp",
        "none",
        "Prices and market data, read only",
    ),
    preset(
        "daloopa",
        "Daloopa",
        "finance",
        "https://mcp.daloopa.com/server/mcp",
        "oauth",
        "Company fundamentals and KPIs",
    ),
    preset("morningstar", "Morningstar", "finance", "https://mcp.morningstar.com/mcp", "oauth", "Investment research"),
    preset("mt_newswires", "MT Newswires", "finance", "https://mcp.mtnewswires.com/mcp", "oauth", "Financial news"),
    preset(
        "pitchbook",
        "PitchBook",
        "finance",
        "https://premium.mcp.pitchbook.com/mcp",
        "oauth",
        "Companies, deals and investors",
    ),
    preset("quartr", "Quartr", "finance", "https://mcp.quartr.com/mcp", "oauth", "Earnings calls and filings"),
    preset("square", "Square", "finance", "https://mcp.squareup.com/mcp", "oauth", "Transactions and merchant data"),
    preset("stripe", "Stripe", "finance", "https://mcp.stripe.com/", "oauth", "Payments data and Stripe API"),
    preset(
        "open_targets",
        "Open Targets",
        "health",
        "https://mcp.platform.opentargets.org/mcp",
        "none",
        "Drug target evidence",
    ),
    preset("deel", "Deel", "legal", "https://api.letsdeel.com/mcp", "oauth", "Workforce, contracts and payroll"),
    preset("docusign", "Docusign", "legal", "https://mcp.docusign.com/mcp", "oauth", "Agreements and workflows"),
    preset("midpage", "Midpage", "legal", "https://app.midpage.ai/mcp", "oauth", "Case law research"),
    preset(
        "netdocuments",
        "NetDocuments",
        "legal",
        "",
        "oauth",
        "Legal documents; paste the MCP address from your NetDocuments admin",
    ),
    preset("trivago", "trivago", "lifestyle", "https://mcp.trivago.com/mcp", "none", "Hotel search and prices"),
    preset("guru", "Guru", "productivity", "https://mcp.api.getguru.com/mcp", "oauth", "Company knowledge"),
    preset("notion", "Notion", "productivity", "https://mcp.notion.com/mcp", "oauth", "Pages and databases"),
    preset("todoist", "Todoist", "productivity", "https://ai.todoist.net/mcp", "oauth", "Tasks and projects"),
    preset("asana", "Asana", "projects", "https://mcp.asana.com/v2/mcp", "oauth", "Tasks, projects and goals"),
    preset(
        "atlassian",
        "Jira and Confluence",
        "projects",
        "https://mcp.atlassian.com/v2/mcp",
        "oauth",
        "Jira issues and Confluence pages",
    ),
    preset("linear", "Linear", "projects", "https://mcp.linear.app/mcp", "oauth", "Issues and projects"),
    preset("monday", "monday.com", "projects", "https://mcp.monday.com/mcp", "oauth", "Boards, items and dashboards"),
    preset("dice", "Dice", "research", "https://mcp.dice.com/mcp", "none", "Tech job search"),
    preset(
        "hugging_face",
        "Hugging Face",
        "research",
        "https://huggingface.co/mcp",
        "none",
        "Models, datasets, papers and Spaces",
    ),
    preset(
        "similarweb",
        "Similarweb",
        "research",
        "https://mcp.similarweb.com/",
        "oauth",
        "Web traffic and market data",
    ),
    preset(
        "wiley",
        "Wiley Scholar Gateway",
        "research",
        "https://connector.scholargateway.ai/mcp",
        "oauth",
        "Scholarly research with citations",
    ),
    preset("apollo", "Apollo.io", "sales", "https://mcp.apollo.io/mcp", "oauth", "Prospects and enrichment"),
    preset("bitly", "Bitly", "sales", "https://api-ssl.bitly.com/v4/mcp", "oauth", "Short links and QR codes"),
    preset("klaviyo", "Klaviyo", "sales", "https://mcp.klaviyo.com/mcp", "oauth", "Campaigns and metrics"),
    preset(
        "wordpress",
        "WordPress.com",
        "sales",
        "https://public-api.wordpress.com/wpcom/v2/mcp/v1",
        "oauth",
        "Sites, posts and domains",
    ),
    // Checked to answer MCP's initialize call: a 200 for the open ones, and a 401 that names the OAuth metadata for
    // the ones that sign in.
    preset(
        "figma",
        "Figma",
        "design",
        "https://mcp.figma.com/mcp",
        "oauth",
        "Design files, frames, components and variables",
    ),
    preset("miro", "Miro", "design", "https://mcp.miro.com/", "oauth", "Boards, diagrams and sticky notes"),
    preset("webflow", "Webflow", "design", "https://mcp.webflow.com/mcp", "oauth", "Sites, pages and CMS collections"),
    preset(
        "cloudflare",
        "Cloudflare",
        "development",
        "https://mcp.cloudflare.com/mcp",
        "oauth",
        "Workers, DNS, storage and account resources",
    ),
    preset(
        "neon",
        "Neon",
        "development",
        "https://mcp.neon.tech/mcp",
        "oauth",
        "Postgres projects, branches and queries",
    ),
    preset(
        "prisma",
        "Prisma Postgres",
        "development",
        "https://mcp.prisma.io/mcp",
        "oauth",
        "Prisma Postgres databases and migrations",
    ),
    preset(
        "netlify",
        "Netlify",
        "development",
        "https://netlify-mcp.netlify.app/mcp",
        "oauth",
        "Sites, deploys and functions",
    ),
    preset(
        "render",
        "Render",
        "development",
        "https://mcp.render.com/mcp",
        "oauth",
        "Services, deploys, logs and metrics",
    ),
    preset("semgrep", "Semgrep", "development", "https://mcp.semgrep.ai/mcp", "oauth", "Security scans of code"),
    preset(
        "pagerduty",
        "PagerDuty",
        "development",
        "https://mcp.pagerduty.com/mcp",
        "oauth",
        "Incidents, services and on-call",
    ),
    preset(
        "context7",
        "Context7",
        "development",
        "https://mcp.context7.com/mcp",
        "none",
        "Current documentation for libraries and frameworks",
    ),
    preset(
        "mongodb",
        "MongoDB Atlas",
        "data",
        "https://mcp.mongodb.com/mcp",
        "oauth",
        "Atlas clusters, databases and queries",
    ),
    preset(
        "posthog",
        "PostHog",
        "data",
        "https://mcp.posthog.com/mcp",
        "oauth",
        "Product analytics, feature flags and errors",
    ),
    preset(
        "amplitude",
        "Amplitude",
        "data",
        "https://mcp.amplitude.com/mcp",
        "oauth",
        "Product analytics, charts and experiments",
    ),
    preset(
        "grafana",
        "Grafana",
        "data",
        "https://mcp.grafana.com/mcp",
        "oauth",
        "Dashboards, metrics, logs and alerts",
    ),
    preset(
        "airtable",
        "Airtable",
        "productivity",
        "https://mcp.airtable.com/mcp",
        "oauth",
        "Bases, tables and records",
    ),
    preset("clickup", "ClickUp", "projects", "https://mcp.clickup.com/mcp", "oauth", "Tasks, docs and goals"),
    preset(
        "cal_com",
        "Cal.com",
        "communication",
        "https://mcp.cal.com/mcp",
        "oauth",
        "Bookings, event types and availability",
    ),
    preset(
        "paypal",
        "PayPal",
        "finance",
        "https://mcp.paypal.com/mcp",
        "oauth",
        "Invoices, orders, payments and disputes",
    ),
    preset(
        "plaid",
        "Plaid",
        "finance",
        "https://mcp.plaid.com/mcp",
        "oauth",
        "Plaid items, institutions and developer tools",
    ),
    preset("ramp", "Ramp", "finance", "https://mcp.ramp.com/mcp", "oauth", "Cards, spend, bills and reimbursements"),
    preset(
        "tavily",
        "Tavily",
        "research",
        "https://mcp.tavily.com/mcp",
        "oauth",
        "Web search, extraction and crawling",
    ),
    preset("exa", "Exa", "research", "https://mcp.exa.ai/mcp", "none", "Web and code search"),
    preset(
        "deepwiki",
        "DeepWiki",
        "research",
        "https://mcp.deepwiki.com/mcp",
        "none",
        "Questions about any public GitHub repository",
    ),
    preset(
        "microsoft_learn",
        "Microsoft Learn",
        "research",
        "https://learn.microsoft.com/api/mcp",
        "none",
        "Microsoft and Azure documentation",
    ),
    preset(
        "aws_knowledge",
        "AWS Knowledge",
        "research",
        "https://knowledge-mcp.global.api.aws",
        "none",
        "AWS documentation and guidance",
    ),
    preset(
        "cloudflare_docs",
        "Cloudflare Docs",
        "research",
        "https://docs.mcp.cloudflare.com/mcp",
        "none",
        "Cloudflare documentation",
    ),
];

pub fn presets() -> &'static [Preset] {
    PRESETS
}

/// The website whose icon stands for a preset: its own domain where the MCP address sits elsewhere or is per account.
fn icon_site(preset: &Preset) -> Option<String> {
    let known = match preset.id {
        "gmail" => Some("mail.google.com"),
        "google_calendar" => Some("calendar.google.com"),
        "google_drive" => Some("drive.google.com"),
        "github" => Some("github.com"),
        "databricks" => Some("databricks.com"),
        "snowflake" => Some("snowflake.com"),
        "netdocuments" => Some("netdocuments.com"),
        "salesforce" => Some("salesforce.com"),
        "crypto_com" => Some("crypto.com"),
        "hugging_face" => Some("huggingface.co"),
        "wiley" => Some("wiley.com"),
        "microsoft_learn" => Some("learn.microsoft.com"),
        "aws_knowledge" => Some("aws.amazon.com"),
        "cloudflare_docs" => Some("cloudflare.com"),
        "netlify" => Some("netlify.com"),
        "prisma" => Some("prisma.io"),
        "mongodb" => Some("mongodb.com"),
        _ => None,
    };
    if let Some(site) = known {
        return Some(site.to_string());
    }
    let host = url::Url::parse(preset.url).ok()?.host_str()?.to_string();
    // The registrable domain: the last two labels (mcp.slack.com -> slack.com).
    let labels: Vec<&str> = host.split('.').collect();
    Some(labels[labels.len().saturating_sub(2)..].join("."))
}

/// A preset's icon from its own website (apple-touch-icon, then favicon), as a data URL for the app's pages, which
/// load no images from the network themselves. Follows the network policy; `None` when there is none to fetch.
pub async fn preset_icon(workspace: &Path, id: &str) -> Result<Option<String>> {
    let preset = PRESETS.iter().find(|p| p.id == id).with_context(|| format!("no connector preset named {id}"))?;
    let Some(site) = icon_site(preset) else { return Ok(None) };
    let policy = crate::network::load(workspace)?;
    for path in ["apple-touch-icon.png", "favicon.ico"] {
        let url = url::Url::parse(&format!("https://{site}/{path}"))?;
        if crate::network::check_url(&policy, &url, Destination::Public).is_err() {
            return Ok(None);
        }
        let response = crate::network::client(Destination::Public)
            .get(url)
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await;
        let Ok(response) = response else { continue };
        let Ok(response) = crate::network::ensure_success(response).await else { continue };
        let Ok(bytes) = crate::network::read_limited(response, 256 << 10).await else { continue };
        let media = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if bytes.starts_with(&[0, 0, 1, 0]) {
            "image/x-icon"
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            "image/jpeg"
        } else if bytes.starts_with(b"GIF8") {
            "image/gif"
        } else {
            continue;
        };
        return Ok(Some(format!("data:{media};base64,{}", crate::api::base64(&bytes))));
    }
    Ok(None)
}

pub fn add_preset(workspace: &Path, id: &str, address: Option<&str>) -> Result<Server> {
    let preset = PRESETS.iter().find(|p| p.id == id).with_context(|| format!("no connector preset named {id}"))?;
    let url = match (preset.url, address.map(str::trim).filter(|a| !a.is_empty())) {
        ("", Some(address)) => address.to_string(),
        ("", None) => bail!("{} runs on an address that belongs to your account; paste that MCP address", preset.name),
        (url, _) => url.to_string(),
    };
    let auth = match preset.auth {
        "oauth" => Auth::Oauth,
        "token" => Auth::Bearer,
        _ => Auth::None,
    };
    add(workspace, preset.id, preset.name, preset.description, Transport::Http { url, auth })
}

#[cfg(test)]
mod preset_icon_tests {
    use super::*;

    #[test]
    fn every_preset_has_a_site_for_its_icon() {
        for preset in PRESETS {
            let site = icon_site(preset).unwrap_or_else(|| panic!("{} has no site", preset.id));
            assert!(site.contains('.') && !site.starts_with('.'), "{}: {site}", preset.id);
        }
        assert_eq!(icon_site(PRESETS.iter().find(|p| p.id == "slack-mcp").unwrap()).as_deref(), Some("slack.com"));
    }

    /// Reaches the network: `cargo test -p cascade-cli preset_icon -- --ignored`. Needs direct TLS: behind a proxy that
    /// re-signs HTTPS with its own certificate the sites are rightly refused and no icon comes back.
    #[tokio::test]
    #[ignore]
    async fn icons_come_back_as_data_urls() {
        let dir = extras::tmp::tempdir().unwrap();
        let mut policy = crate::network::load(dir.path()).unwrap();
        policy.mode = crate::network::Mode::Allow;
        crate::network::save(dir.path(), &policy).unwrap();
        let mut found = 0;
        for id in ["slack-mcp", "figma", "github", "notion"] {
            if let Some(url) = preset_icon(dir.path(), id).await.unwrap() {
                assert!(url.starts_with("data:image/"), "{id}");
                found += 1;
            }
        }
        assert!(found >= 2, "only {found} icons");
    }
}
