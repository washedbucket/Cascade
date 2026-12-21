//! The API gateway: an OpenAI-compatible server on this computer for other apps, with keys, scopes, approval of each
//! new app, limits, combined models and billing by your own prices.

use crate::network::http::{Request, Response, constant_eq, read_request};
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Duration as Days, Utc};
use extras::sha2::{Digest, Sha256};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

pub const DEFAULT_PORT: u16 = 8686;
const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 8 << 20;
const APPROVAL_WAIT: Duration = Duration::from_secs(90);
const CLIENT_DAYS: i64 = 30;
const REPLY_TIMEOUT: Duration = Duration::from_secs(600);
const PURPOSE: &str = "gateway-keys";
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Limits {
    pub per_minute: u32,
    pub daily_tokens: Option<u64>,
    pub monthly_budget: Option<f64>,
}

impl Default for Limits {
    fn default() -> Self {
        Self { per_minute: 30, daily_tokens: None, monthly_budget: None }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Scopes {
    pub models: Vec<String>,
    pub cloud: bool,
    /// Apps using this key need no approval (the key `cascade start` makes for the agents you launch yourself).
    pub trusted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Client {
    pub id: String,
    pub label: String,
    pub approved: DateTime<Utc>,
    #[serde(default)]
    pub last_seen: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Key {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "String::is_empty", default)]
    hash: String,
    pub created: DateTime<Utc>,
    #[serde(default)]
    pub last_used: Option<DateTime<Utc>>,
    #[serde(default)]
    pub scopes: Scopes,
    #[serde(default)]
    pub limits: Limits,
    #[serde(default)]
    pub clients: Vec<Client>,
    #[serde(default)]
    pub revoked: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Store {
    keys: Vec<Key>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Price {
    pub input_per_million: f64,
    pub output_per_million: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Billing {
    pub prices: BTreeMap<String, Price>,
    pub monthly_budget: Option<f64>,
}

fn directory(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("gateway")
}

/// The opened key store, kept until the file changes: every request checks its key, and decrypting and parsing the
/// store each time was most of the gateway's own work per request.
static STORE: crate::config::FileMemo<Option<Store>> = crate::config::FileMemo::new();

fn load(workspace: &Path) -> Result<Store> {
    let path = directory(workspace).join("keys");
    if !path.exists() {
        return Ok(Store::default());
    }
    let read = || -> Result<Store> {
        let key = crate::vault::master_key(workspace)?;
        let bytes = crate::vault::open(&key, PURPOSE, "keys", &crate::vault::read_bounded(&path, 4 << 20)?)?;
        Ok(serde_json::from_slice(&bytes)?)
    };
    match STORE.get(&path, || read().ok()) {
        Some(store) => Ok(store),
        None => {
            // Forgotten before and after, so a revoked key is never served from memory, even within one clock tick.
            STORE.forget(&path);
            read()
        }
    }
}

fn save(workspace: &Path, store: &Store) -> Result<()> {
    std::fs::create_dir_all(directory(workspace))?;
    let key = crate::vault::master_key(workspace)?;
    let path = directory(workspace).join("keys");
    STORE.forget(&path);
    let written =
        crate::config::write_atomic(&path, &crate::vault::seal(&key, PURPOSE, "keys", &serde_json::to_vec(store)?)?);
    STORE.forget(&path);
    written
}

fn hash(secret: &str) -> String {
    Sha256::digest(secret.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn clean_label(label: &str) -> Result<String> {
    let label: String = label.chars().filter(|c| !c.is_control()).take(80).collect::<String>().trim().to_string();
    ensure!(!label.is_empty(), "give the key a name");
    Ok(label)
}

pub fn create_key(workspace: &Path, label: &str, scopes: Scopes, limits: Limits) -> Result<(Key, String)> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load(workspace)?;
    ensure!(store.keys.len() < 100, "remove an old key first");
    let id: String = crate::vault::random_bytes::<6>()?.iter().map(|b| format!("{b:02x}")).collect();
    let secret: String = format!(
        "tk_{id}_{}",
        crate::vault::random_bytes::<32>()?.iter().map(|b| format!("{b:02x}")).collect::<String>()
    );
    let key = Key {
        id,
        label: clean_label(label)?,
        hash: hash(&secret),
        created: Utc::now(),
        last_used: None,
        scopes,
        limits,
        clients: Vec::new(),
        revoked: false,
    };
    store.keys.push(key.clone());
    save(workspace, &store)?;
    Ok((Key { hash: String::new(), ..key }, secret))
}

pub fn keys(workspace: &Path) -> Result<Vec<Key>> {
    Ok(load(workspace)?.keys.into_iter().map(|k| Key { hash: String::new(), ..k }).collect())
}

fn edit(workspace: &Path, id: &str, change: impl FnOnce(&mut Key) -> Result<()>) -> Result<Key> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load(workspace)?;
    let key = store.keys.iter_mut().find(|k| k.id == id).with_context(|| format!("no key {id}"))?;
    change(key)?;
    let out = Key { hash: String::new(), ..key.clone() };
    save(workspace, &store)?;
    Ok(out)
}

pub fn update_key(workspace: &Path, id: &str, label: Option<&str>, scopes: Scopes, limits: Limits) -> Result<Key> {
    edit(workspace, id, |key| {
        if let Some(label) = label {
            key.label = clean_label(label)?;
        }
        key.scopes = scopes;
        key.limits = limits;
        Ok(())
    })
}

pub fn revoke(workspace: &Path, id: &str) -> Result<Key> {
    edit(workspace, id, |key| {
        key.revoked = true;
        key.clients.clear();
        Ok(())
    })
}

pub fn delete_key(workspace: &Path, id: &str) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load(workspace)?;
    let before = store.keys.len();
    store.keys.retain(|k| k.id != id);
    ensure!(store.keys.len() < before, "no key {id}");
    save(workspace, &store)
}

pub fn forget_client(workspace: &Path, key: &str, client: &str) -> Result<Key> {
    edit(workspace, key, |key| {
        key.clients.retain(|c| c.id != client);
        Ok(())
    })
}

pub fn billing(workspace: &Path) -> Billing {
    std::fs::read(directory(workspace).join("billing.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn set_billing(workspace: &Path, billing: &Billing) -> Result<()> {
    for (model, price) in &billing.prices {
        ensure!(
            model.len() <= 200
                && price.input_per_million >= 0.0
                && price.output_per_million >= 0.0
                && price.input_per_million.is_finite()
                && price.output_per_million.is_finite(),
            "prices must be positive numbers"
        );
    }
    ensure!(billing.monthly_budget.is_none_or(|b| b >= 0.0 && b.is_finite()), "the budget must be a positive number");
    std::fs::create_dir_all(directory(workspace))?;
    crate::config::write_atomic(&directory(workspace).join("billing.json"), &serde_json::to_vec_pretty(billing)?)
}

/// How a combined model picks among its members.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Strategy {
    /// The first member that answers, in the listed order.
    #[default]
    Fallback,
    /// Members take turns; one that fails hands the request to the next.
    Balance,
}

/// One model name apps can ask for that stands for several local or hosted models, so the API keeps answering
/// when one of them is busy, missing, rate limited or offline.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Router {
    pub name: String,
    pub strategy: Strategy,
    pub members: Vec<String>,
    /// How long one member may take before the next one is asked.
    pub timeout_secs: u64,
}

impl Default for Router {
    fn default() -> Self {
        Self { name: String::new(), strategy: Strategy::Fallback, members: Vec::new(), timeout_secs: 120 }
    }
}

pub fn routers(workspace: &Path) -> Vec<Router> {
    std::fs::read(directory(workspace).join("routers.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn set_routers(workspace: &Path, routers: &[Router]) -> Result<()> {
    ensure!(routers.len() <= 64, "keep it to 64 combined models");
    let mut names = std::collections::HashSet::new();
    for r in routers {
        let name = r.name.trim();
        ensure!(
            !name.is_empty() && name.len() <= 80 && !name.chars().any(char::is_control),
            "give each combined model a name of up to 80 characters"
        );
        ensure!(names.insert(name.to_lowercase()), "two combined models are named {name}");
        ensure!(!r.members.is_empty() && r.members.len() <= 16, "{name} needs 1 to 16 models");
        ensure!(r.members.iter().all(|m| !m.trim().is_empty() && m.len() <= 300), "{name} has an empty model");
        ensure!(
            (5..=REPLY_TIMEOUT.as_secs()).contains(&r.timeout_secs),
            "the wait for one model must be 5 to {} seconds",
            REPLY_TIMEOUT.as_secs()
        );
    }
    let clean: Vec<Router> = routers
        .iter()
        .map(|r| Router {
            name: r.name.trim().to_string(),
            members: r.members.iter().map(|m| m.trim().to_string()).collect(),
            ..r.clone()
        })
        .collect();
    std::fs::create_dir_all(directory(workspace))?;
    crate::config::write_atomic(&directory(workspace).join("routers.json"), &serde_json::to_vec_pretty(&clean)?)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Usage {
    pub at: DateTime<Utc>,
    pub key: String,
    pub client: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost: Option<f64>,
    pub ok: bool,
}

fn usage_log(workspace: &Path) -> crate::vault::log::Log<'_> {
    crate::vault::log::Log {
        workspace,
        path: directory(workspace).join("usage.log"),
        purpose: "gateway-usage",
        id: "usage",
        max_record: 2048,
        max_file: 16 << 20,
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Totals {
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost: f64,
    pub unpriced_requests: u64,
    pub estimated: bool,
}

pub fn totals(workspace: &Path, key: Option<&str>, since: DateTime<Utc>) -> Result<Totals> {
    let entries: Vec<Usage> =
        usage_log(workspace).read(|u: &Usage| u.at >= since && key.is_none_or(|k| u.key == k), usize::MAX)?;
    let mut out = Totals { estimated: true, ..Default::default() };
    for usage in entries {
        out.requests += 1;
        out.input_tokens += usage.input_tokens;
        out.output_tokens += usage.output_tokens;
        match usage.cost {
            Some(cost) => out.cost += cost,
            None => out.unpriced_requests += 1,
        }
    }
    Ok(out)
}

pub fn estimate_tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(4)
}

fn month_start() -> DateTime<Utc> {
    use chrono::Datelike;
    let now = Utc::now();
    now.date_naive().with_day(1).and_then(|d| d.and_hms_opt(0, 0, 0)).map(|d| d.and_utc()).unwrap_or(now)
}

#[derive(Debug, Clone, Serialize)]
pub struct Pending {
    pub id: String,
    pub key: String,
    pub key_label: String,
    pub client: String,
    pub client_label: String,
    pub code: String,
    pub at: DateTime<Utc>,
}

pub type Approver = Arc<dyn Fn(Pending) + Send + Sync>;

/// One request the gateway answered, for the live traffic view (kept in memory only, the last 500).
#[derive(Debug, Clone, Serialize)]
pub struct Traffic {
    pub at: DateTime<Utc>,
    pub method: String,
    pub path: String,
    pub key: String,
    pub model: String,
    pub status: u16,
    pub millis: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

const TRAFFIC_KEPT: usize = 500;

pub struct Gateway {
    workspace: PathBuf,
    port: u16,
    approver: Option<Approver>,
    pending: Mutex<HashMap<String, (Pending, Option<bool>)>>,
    wake: tokio::sync::Notify,
    rate: Mutex<HashMap<String, VecDeque<Instant>>>,
    traffic: Mutex<VecDeque<Traffic>>,
    /// Listening on every interface for devices on the local network (set before `serve`).
    lan: std::sync::atomic::AtomicBool,
    /// Host names requests may carry besides loopback, such as an open tunnel's address.
    hosts: Mutex<Vec<String>>,
    /// The next member each balancing combined model starts with.
    turns: Mutex<HashMap<String, usize>>,
}

/// This computer's address on the local network (the interface a route to the internet would use; nothing is sent).
pub fn lan_address() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(("192.0.2.1", 9)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    crate::network::is_lan(ip).then_some(ip)
}

fn error(status: u16, kind: &str, message: &str) -> Response {
    Response::new(status, "application/json", json!({ "error": { "message": message, "type": kind } }).to_string())
}

fn random_id(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    extras::random::fill(&mut buffer)
        .expect("the operating system gave no random bytes; an all-zero identifier would be guessable");
    buffer.iter().map(|b| format!("{b:02x}")).collect()
}

impl Gateway {
    pub fn new(workspace: &Path, port: u16, approver: Option<Approver>) -> Arc<Self> {
        Arc::new(Self {
            workspace: workspace.to_path_buf(),
            port,
            approver,
            pending: Mutex::new(HashMap::new()),
            wake: tokio::sync::Notify::new(),
            rate: Mutex::new(HashMap::new()),
            traffic: Mutex::new(VecDeque::new()),
            lan: Default::default(),
            hosts: Mutex::new(Vec::new()),
            turns: Mutex::new(HashMap::new()),
        })
    }

    /// Serve devices on the local network too (takes effect when `serve` starts).
    pub fn set_lan(&self, on: bool) {
        self.lan.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn lan(&self) -> bool {
        self.lan.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Accept requests addressed to `host` (an open tunnel's name); `None` forgets the extra names.
    pub fn allow_host(&self, host: Option<&str>) {
        let mut hosts = self.hosts.lock().unwrap_or_else(|e| e.into_inner());
        hosts.clear();
        hosts.extend(host.map(|h| h.trim_start_matches("https://").trim_end_matches('/').to_ascii_lowercase()));
    }

    /// Whether a Host header names this gateway: loopback always; this computer's LAN address with LAN on; an open
    /// tunnel's name. Other names are refused so a web page cannot rebind its own domain to the gateway.
    fn host_allowed(&self, host: &str) -> bool {
        let host = host.to_ascii_lowercase();
        if host == format!("127.0.0.1:{}", self.port) || host == format!("localhost:{}", self.port) {
            return true;
        }
        if self.lan()
            && let Some(ip) = lan_address()
            && (host == format!("{ip}:{}", self.port) || host == format!("[{ip}]:{}", self.port))
        {
            return true;
        }
        self.hosts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|h| *h == host || host.strip_suffix(":443") == Some(h.as_str()))
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The latest requests, newest last.
    pub fn traffic(&self) -> Vec<Traffic> {
        self.traffic.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }

    pub fn clear_traffic(&self) {
        self.traffic.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Answers one request and notes it in the traffic view.
    pub async fn handle_logged(&self, request: Request) -> Response {
        let started = Instant::now();
        let (method, path) = (request.method.clone(), request.path.clone());
        let model = serde_json::from_slice::<Value>(&request.body)
            .ok()
            .and_then(|b| b["model"].as_str().map(str::to_string))
            .unwrap_or_default();
        let key = self.authenticate(&request).map(|k| k.label).unwrap_or_default();
        let response = self.handle(request).await;
        let usage =
            serde_json::from_slice::<Value>(&response.body).ok().map(|b| b["usage"].clone()).unwrap_or(Value::Null);
        let entry = Traffic {
            at: Utc::now(),
            method,
            path,
            key,
            model,
            status: response.status,
            millis: started.elapsed().as_millis() as u64,
            input_tokens: usage["prompt_tokens"].as_u64().or(usage["input_tokens"].as_u64()).unwrap_or(0),
            output_tokens: usage["completion_tokens"].as_u64().or(usage["output_tokens"].as_u64()).unwrap_or(0),
        };
        let mut traffic = self.traffic.lock().unwrap_or_else(|e| e.into_inner());
        traffic.push_back(entry);
        while traffic.len() > TRAFFIC_KEPT {
            traffic.pop_front();
        }
        response
    }

    pub fn pending(&self) -> Vec<Pending> {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .filter(|(_, answer)| answer.is_none())
            .map(|(p, _)| p.clone())
            .collect()
    }

    pub fn answer(&self, id: &str, allow: bool) -> Result<()> {
        let pending = {
            let mut map = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            let entry = map.get_mut(id).context("this approval is unknown or expired")?;
            entry.1 = Some(allow);
            entry.0.clone()
        };
        if allow {
            edit(&self.workspace, &pending.key, |key| {
                key.clients.retain(|c| c.id != pending.client);
                key.clients.push(Client {
                    id: pending.client.clone(),
                    label: pending.client_label.clone(),
                    approved: Utc::now(),
                    last_seen: None,
                });
                Ok(())
            })?;
        }
        self.wake.notify_waiters();
        Ok(())
    }

    fn limited(&self, key: &str, per_minute: u32) -> bool {
        let mut rate = self.rate.lock().unwrap_or_else(|e| e.into_inner());
        let window = rate.entry(key.to_string()).or_default();
        let now = Instant::now();
        while window.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60)) {
            window.pop_front();
        }
        if window.len() as u32 >= per_minute.max(1) {
            return true;
        }
        window.push_back(now);
        false
    }

    fn authenticate(&self, request: &Request) -> Result<Key, Response> {
        let header = request.headers.get("authorization").map(String::as_str).unwrap_or("");
        // Anthropic-style clients send the key in x-api-key instead of a bearer header.
        let secret = header
            .strip_prefix("Bearer ")
            .or_else(|| header.strip_prefix("bearer "))
            .or_else(|| request.headers.get("x-api-key").map(String::as_str))
            .unwrap_or("")
            .trim();
        let id = secret.strip_prefix("tk_").and_then(|s| s.split('_').next()).unwrap_or("");
        let store = load(&self.workspace).map_err(|_| error(500, "server_error", "the key store could not be read"))?;
        let found = store.keys.into_iter().find(|k| k.id == id && !id.is_empty());
        match found {
            Some(key) if constant_eq(hash(secret).as_bytes(), key.hash.as_bytes()) && !key.revoked => Ok(key),
            _ => Err(error(401, "invalid_api_key", "the Cascade key is missing, wrong or revoked")),
        }
    }

    async fn approved(&self, key: &Key, request: &Request) -> Result<String, Response> {
        let agent: String = request
            .headers
            .get("user-agent")
            .map(String::as_str)
            .unwrap_or("unknown app")
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect();
        let client: String = Sha256::digest(format!("{}\n{agent}", key.id).as_bytes())
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect();
        let fresh = key.clients.iter().any(|c| c.id == client && Utc::now() - c.approved < Days::days(CLIENT_DAYS));
        if fresh || key.scopes.trusted {
            return Ok(client);
        }
        let existing = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .find(|(p, answer)| p.client == client && answer.is_none())
            .map(|(p, _)| p.clone());
        let pending = match existing {
            Some(pending) => pending,
            None => {
                let pending = Pending {
                    id: random_id(8),
                    key: key.id.clone(),
                    key_label: key.label.clone(),
                    client: client.clone(),
                    client_label: agent,
                    code: format!("{:06}", u32::from_str_radix(&random_id(4), 16).unwrap_or(0) % 1_000_000),
                    at: Utc::now(),
                };
                self.pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(pending.id.clone(), (pending.clone(), None));
                if let Some(approver) = &self.approver {
                    approver(pending.clone());
                }
                pending
            }
        };
        let deadline = Instant::now() + APPROVAL_WAIT;
        loop {
            let notified = self.wake.notified();
            let answer = self.pending.lock().unwrap_or_else(|e| e.into_inner()).get(&pending.id).and_then(|(_, a)| *a);
            match answer {
                Some(true) => {
                    self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&pending.id);
                    return Ok(client);
                }
                Some(false) => {
                    self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&pending.id);
                    return Err(error(403, "client_denied", "this app was denied in Cascade"));
                }
                None => {}
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() || tokio::time::timeout(left, notified).await.is_err() {
                return Err(error(
                    403,
                    "approval_required",
                    &format!("approve this app in Cascade; the approval code is {}", pending.code),
                ));
            }
        }
    }

    pub async fn handle(&self, request: Request) -> Response {
        if !crate::features::enabled(&self.workspace, "gateway") || crate::security::guard::lockdown(&self.workspace) {
            return error(503, "unavailable", "the Cascade API gateway is turned off");
        }
        let host = request.headers.get("host").map(String::as_str).unwrap_or("");
        if !self.host_allowed(host) {
            return error(403, "forbidden", "unexpected host");
        }
        if request.headers.contains_key("origin") || request.headers.get("sec-fetch-site").is_some_and(|s| s != "none")
        {
            return error(403, "forbidden", "web pages cannot use the Cascade API");
        }
        let key = match self.authenticate(&request) {
            Ok(key) => key,
            Err(response) => return response,
        };
        let client = match self.approved(&key, &request).await {
            Ok(client) => client,
            Err(response) => return response,
        };
        if self.limited(&key.id, key.limits.per_minute) {
            return error(429, "rate_limit", "too many requests for this key; try again in a minute");
        }
        // "Last used" is for the keys screen, so it is written at most once a minute rather than on every request.
        let stale = |t: Option<DateTime<Utc>>| t.is_none_or(|t| Utc::now() - t > Days::seconds(60));
        if stale(key.last_used) || key.clients.iter().find(|c| c.id == client).is_some_and(|c| stale(c.last_seen)) {
            let _ = edit(&self.workspace, &key.id, |k| {
                k.last_used = Some(Utc::now());
                if let Some(c) = k.clients.iter_mut().find(|c| c.id == client) {
                    c.last_seen = Some(Utc::now());
                }
                Ok(())
            });
        }
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/v1/models") => self.models(&key),
            ("POST", "/v1/chat/completions") | ("POST", "/v1/messages") | ("POST", "/v1/responses") => {
                // The same answer in the chat-completions, Anthropic Messages and OpenAI Responses shapes, so that
                // the coding agents (ANTHROPIC_BASE_URL), Codex, OpenCode and other agents can use any model, tools included.
                let body = match serde_json::from_slice::<Value>(&request.body) {
                    Ok(body) => body,
                    Err(_) => return error(400, "invalid_request_error", "the body is not JSON"),
                };
                let stream = body["stream"].as_bool().unwrap_or(false);
                let chat = match request.path.as_str() {
                    "/v1/messages" => from_anthropic(&body),
                    "/v1/responses" => from_responses(&body),
                    _ => body,
                };
                match self.reply(&key, &client, &chat).await {
                    Ok(reply) => match request.path.as_str() {
                        "/v1/messages" => to_anthropic(&reply, stream),
                        "/v1/responses" => to_responses(&reply, stream),
                        _ => to_chat(&reply, stream),
                    },
                    Err(e) => error(400, "invalid_request_error", &format!("{e:#}")),
                }
            }
            _ => error(404, "not_found", "unknown endpoint"),
        }
    }

    fn allowed_models(&self, key: &Key) -> Vec<crate::model::capability::Candidate> {
        crate::model::adapter::catalog(&self.workspace)
            .into_iter()
            .filter(|c| {
                (c.local || key.scopes.cloud)
                    && (key.scopes.models.is_empty() || key.scopes.models.contains(&c.reference))
            })
            .collect()
    }

    /// Combined models this key may use, each with the members it may reach.
    fn usable_routers(&self, key: &Key, allowed: &[crate::model::capability::Candidate]) -> Vec<(Router, Vec<String>)> {
        routers(&self.workspace)
            .into_iter()
            .filter(|r| key.scopes.models.is_empty() || key.scopes.models.contains(&r.name))
            .filter_map(|r| {
                let members: Vec<String> = r
                    .members
                    .iter()
                    .filter_map(|m| {
                        allowed.iter().find(|c| &c.reference == m || &c.label == m).map(|c| c.reference.clone())
                    })
                    .collect();
                (!members.is_empty()).then_some((r, members))
            })
            .collect()
    }

    /// The models to ask, in order, and how long each may take.
    fn route(&self, key: &Key, wanted: &str) -> Result<Vec<(String, Duration)>> {
        let allowed = self.allowed_models(key);
        let default = || -> Result<String> {
            let default = crate::model::adapter::default_reference(&self.workspace)?;
            allowed
                .iter()
                .find(|c| c.reference == default)
                .or(allowed.first())
                .map(|c| c.reference.clone())
                .context("this key has no models it may use")
        };
        if wanted.is_empty() || wanted == "default" {
            return Ok(vec![(default()?, REPLY_TIMEOUT)]);
        }
        if let Some(c) = allowed.iter().find(|c| c.reference == wanted || c.label == wanted) {
            return Ok(vec![(c.reference.clone(), REPLY_TIMEOUT)]);
        }
        if let Some((router, mut members)) =
            self.usable_routers(key, &allowed).into_iter().find(|(r, _)| r.name.eq_ignore_ascii_case(wanted))
        {
            if router.strategy == Strategy::Balance {
                let mut turns = self.turns.lock().unwrap_or_else(|e| e.into_inner());
                let next = turns.entry(router.name.clone()).or_insert(0);
                let count = members.len();
                members.rotate_left(*next % count);
                *next = next.wrapping_add(1);
            }
            let limit = Duration::from_secs(router.timeout_secs).min(REPLY_TIMEOUT);
            return Ok(members.into_iter().map(|m| (m, limit)).collect());
        }
        // Agents built for one vendor ask for its model names; those map to the default model.
        ensure!(is_vendor_model(wanted), "this key may not use {wanted}");
        Ok(vec![(default()?, REPLY_TIMEOUT)])
    }

    fn models(&self, key: &Key) -> Response {
        let allowed = self.allowed_models(key);
        let mut data: Vec<Value> = self
            .usable_routers(key, &allowed)
            .into_iter()
            .map(|(r, _)| json!({ "id": r.name, "object": "model", "owned_by": "router", "name": r.name }))
            .collect();
        data.extend(allowed.iter().map(|c| json!({ "id": c.reference, "object": "model", "owned_by": if c.local { "local" } else { "provider" }, "name": c.label })));
        Response::new(200, "application/json", json!({ "object": "list", "data": data }).to_string())
    }

    fn budget_left(&self, key: &Key) -> Result<()> {
        if let Some(daily) = key.limits.daily_tokens {
            let today = totals(&self.workspace, Some(&key.id), Utc::now() - Days::days(1))?;
            ensure!(today.input_tokens + today.output_tokens < daily, "this key used its daily token limit");
        }
        if let Some(budget) = key.limits.monthly_budget {
            ensure!(
                totals(&self.workspace, Some(&key.id), month_start())?.cost < budget,
                "this key reached its monthly budget"
            );
        }
        if let Some(budget) = billing(&self.workspace).monthly_budget {
            ensure!(
                totals(&self.workspace, None, month_start())?.cost < budget,
                "the monthly gateway budget is used up"
            );
        }
        Ok(())
    }

    /// One answer for a chat-completions shaped request (the other API shapes are converted to it first). Tools
    /// travel as text in the Hermes format most open models are trained on: their schemas go into the system
    /// prompt, earlier calls and results into the turns, and `<tool_call>` blocks in the answer become calls.
    async fn reply(&self, key: &Key, client: &str, body: &Value) -> Result<Reply> {
        let wanted = body["model"].as_str().unwrap_or("").trim();
        let order = self.route(key, wanted)?;
        self.budget_left(key)?;
        let messages = body["messages"].as_array().context("messages is missing")?;
        ensure!(!messages.is_empty() && messages.len() <= 2000, "send 1 to 2000 messages");
        let mut system = String::new();
        let mut turns: Vec<(String, String)> = Vec::new();
        let mut push = |role: &str, text: String| match turns.last_mut() {
            Some((r, t)) if r == role => {
                t.push_str("\n\n");
                t.push_str(&text);
            }
            _ => turns.push((role.to_string(), text)),
        };
        for message in messages {
            let role = message["role"].as_str().unwrap_or("user");
            let content = text_of(&message["content"]);
            match role {
                "system" | "developer" => {
                    system.push_str(&content);
                    system.push('\n');
                }
                "assistant" => {
                    let mut text = content;
                    for call in message["tool_calls"].as_array().into_iter().flatten() {
                        let arguments = match &call["function"]["arguments"] {
                            Value::String(s) => serde_json::from_str::<Value>(s).unwrap_or(Value::String(s.clone())),
                            other => other.clone(),
                        };
                        text.push_str(&format!(
                            "\n<tool_call>\n{}\n</tool_call>",
                            json!({ "name": call["function"]["name"], "arguments": arguments })
                        ));
                    }
                    push("assistant", text.trim().to_string());
                }
                "tool" => push("user", format!("<tool_response>\n{content}\n</tool_response>")),
                _ => push("user", content),
            }
        }
        let tools: Vec<Value> = body["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| if t["type"] == "function" { Some(t["function"].clone()) } else { None })
            .collect();
        if !tools.is_empty() {
            system.push_str("\n# Tools\n\nYou may call one or more functions to assist with the user query.\n\nYou are provided with function signatures within <tools></tools> XML tags:\n<tools>\n");
            for tool in &tools {
                system.push_str(&tool.to_string());
                system.push('\n');
            }
            system.push_str("</tools>\n\nFor each function call, return a json object with function name and arguments within <tool_call></tool_call> XML tags:\n<tool_call>\n{\"name\": <function-name>, \"arguments\": <args-json-object>}\n</tool_call>\n");
        }
        let (last_role, prompt) = turns.pop().context("send at least one user message")?;
        ensure!(last_role == "user", "the last message must come from the user or a tool");
        let history: Vec<crate::session::Message> =
            turns.into_iter().map(|(role, content)| crate::session::Message::new(role, content)).collect();
        let input_chars: String =
            format!("{system}{}{prompt}", history.iter().map(|m| m.content.as_str()).collect::<String>());
        let input_tokens = estimate_tokens(&input_chars);
        let prices = billing(&self.workspace).prices;
        let mut failures = Vec::new();
        // A combined model asks its members in turn until one answers; a single model is a list of one.
        for (reference, limit) in order {
            let started = Instant::now();
            let outcome = tokio::time::timeout(
                limit,
                crate::model::adapter::complete_chat(
                    &self.workspace,
                    &reference,
                    system.trim(),
                    history.clone(),
                    &prompt,
                ),
            )
            .await
            .context("the model took too long")
            .and_then(|r| r);
            let output_tokens = outcome.as_ref().map(|t| estimate_tokens(t)).unwrap_or(0);
            let cost = prices.get(&reference).map(|p| {
                (input_tokens as f64 * p.input_per_million + output_tokens as f64 * p.output_per_million) / 1_000_000.0
            });
            let _ = usage_log(&self.workspace).append(&Usage {
                at: Utc::now(),
                key: key.id.clone(),
                client: client.to_string(),
                model: reference.clone(),
                input_tokens,
                output_tokens,
                cost,
                ok: outcome.is_ok(),
            });
            let answer = match outcome {
                Ok(answer) => answer,
                Err(err) => {
                    failures.push(format!("{reference}: {err:#}"));
                    continue;
                }
            };
            let (text, calls) = if tools.is_empty() { (answer, Vec::new()) } else { split_calls(&answer) };
            let _ = crate::stats::record(
                &self.workspace,
                &crate::stats::Usage {
                    at: Utc::now(),
                    model: reference.clone(),
                    mode: "gateway".into(),
                    input_tokens,
                    output_tokens,
                    seconds: started.elapsed().as_secs_f64(),
                    ok: true,
                    images: 0,
                    tools: calls.len() as u32,
                },
            );
            return Ok(Reply { model: reference, text, calls, input_tokens, output_tokens });
        }
        match failures.len() {
            1 => bail!("{}", failures.remove(0)),
            _ => bail!("no model answered: {}", failures.join("; ")),
        }
    }
}

/// A model's answer: text, then the tool calls it asked for.
struct Reply {
    model: String,
    text: String,
    calls: Vec<Call>,
    input_tokens: u64,
    output_tokens: u64,
}

struct Call {
    id: String,
    name: String,
    arguments: Value,
}

/// Model names agents ask for by default (of coding agents); Cascade answers them with its default model.
fn is_vendor_model(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["claude", "gpt-", "o3", "o4", "codex", "sonnet", "opus", "haiku"]
        .iter()
        .any(|p| n.starts_with(p) || n.contains(&format!("/{p}")))
}

/// Takes `<tool_call>{json}</tool_call>` blocks out of an answer.
fn split_calls(answer: &str) -> (String, Vec<Call>) {
    let mut text = String::new();
    let mut calls = Vec::new();
    let mut rest = answer;
    while let Some(start) = rest.find("<tool_call>") {
        text.push_str(&rest[..start]);
        let after = &rest[start + "<tool_call>".len()..];
        let (inside, next) = match after.find("</tool_call>") {
            Some(end) => (&after[..end], &after[end + "</tool_call>".len()..]),
            None => (after, ""),
        };
        let body = inside.trim().trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
        match serde_json::from_str::<Value>(body) {
            Ok(v) if v["name"].is_string() => {
                let arguments = match &v["arguments"] {
                    Value::String(s) => serde_json::from_str(s).unwrap_or(json!({})),
                    Value::Null => json!({}),
                    other => other.clone(),
                };
                calls.push(Call { id: random_id(12), name: v["name"].as_str().unwrap_or("").to_string(), arguments });
            }
            _ => text.push_str(&rest[start..start + "<tool_call>".len() + inside.len()]),
        }
        rest = next;
    }
    text.push_str(rest);
    (text.trim().to_string(), calls)
}

fn text_of(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| match p["type"].as_str() {
                Some("text" | "input_text" | "output_text") => p["text"].as_str().map(str::to_string),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// An Anthropic Messages request in the chat-completions shape: `system` first, `tool_use` blocks as tool calls,
/// `tool_result` blocks as tool messages.
fn from_anthropic(body: &Value) -> Value {
    let mut messages = Vec::new();
    let system = text_of(&body["system"]);
    if !system.is_empty() {
        messages.push(json!({ "role": "system", "content": system }));
    }
    for m in body["messages"].as_array().into_iter().flatten() {
        let role = m["role"].as_str().unwrap_or("user");
        let Value::Array(parts) = &m["content"] else {
            messages.push(json!({ "role": role, "content": text_of(&m["content"]) }));
            continue;
        };
        let mut calls = Vec::new();
        let mut text = Vec::new();
        for p in parts {
            match p["type"].as_str() {
                Some("tool_use") => calls.push(json!({ "id": p["id"], "type": "function", "function": { "name": p["name"], "arguments": p["input"].to_string() } })),
                Some("tool_result") => {
                    let mut out = text_of(&p["content"]);
                    if p["is_error"].as_bool().unwrap_or(false) {
                        out = format!("Error: {out}");
                    }
                    messages.push(json!({ "role": "tool", "tool_call_id": p["tool_use_id"], "content": out }));
                }
                Some("text") => text.push(p["text"].as_str().unwrap_or("").to_string()),
                _ => {}
            }
        }
        if !text.is_empty() || !calls.is_empty() {
            let mut message = json!({ "role": role, "content": text.join("\n") });
            if !calls.is_empty() {
                message["tool_calls"] = Value::Array(calls);
            }
            messages.push(message);
        }
    }
    let tools: Vec<Value> = body["tools"].as_array().into_iter().flatten().filter(|t| t["name"].is_string()).map(|t| json!({ "type": "function", "function": { "name": t["name"], "description": t["description"], "parameters": t["input_schema"] } })).collect();
    json!({ "model": body["model"], "messages": messages, "tools": tools })
}

/// An OpenAI Responses request in the chat-completions shape.
fn from_responses(body: &Value) -> Value {
    let mut messages = Vec::new();
    if let Some(instructions) = body["instructions"].as_str().filter(|t| !t.is_empty()) {
        messages.push(json!({ "role": "system", "content": instructions }));
    }
    match &body["input"] {
        Value::String(text) => messages.push(json!({ "role": "user", "content": text })),
        Value::Array(items) => {
            for item in items {
                match item["type"].as_str() {
                    Some("function_call") => messages.push(json!({ "role": "assistant", "content": "", "tool_calls": [{ "id": item["call_id"], "type": "function", "function": { "name": item["name"], "arguments": item["arguments"] } }] })),
                    Some("function_call_output") => messages.push(json!({ "role": "tool", "tool_call_id": item["call_id"], "content": match &item["output"] { Value::String(s) => s.clone(), other => text_of(other) } })),
                    Some("reasoning") => {}
                    _ if item.get("role").is_some() => messages.push(json!({ "role": item["role"].as_str().unwrap_or("user"), "content": text_of(&item["content"]) })),
                    _ => {}
                }
            }
        }
        _ => {}
    }
    let tools: Vec<Value> = body["tools"].as_array().into_iter().flatten().filter(|t| t["type"] == "function").map(|t| json!({ "type": "function", "function": { "name": t["name"], "description": t["description"], "parameters": t["parameters"] } })).collect();
    json!({ "model": body["model"], "messages": messages, "tools": tools })
}

fn sse(events: &[(&str, Value)]) -> Response {
    Response::new(
        200,
        "text/event-stream",
        events.iter().map(|(name, data)| format!("event: {name}\ndata: {data}\n\n")).collect::<String>(),
    )
}

fn to_chat(reply: &Reply, stream: bool) -> Response {
    let id = format!("chatcmpl-{}", random_id(12));
    let created = Utc::now().timestamp();
    let usage = json!({ "prompt_tokens": reply.input_tokens, "completion_tokens": reply.output_tokens, "total_tokens": reply.input_tokens + reply.output_tokens, "estimated": true });
    let calls: Vec<Value> = reply.calls.iter().enumerate().map(|(i, c)| json!({ "index": i, "id": format!("call_{}", c.id), "type": "function", "function": { "name": c.name, "arguments": c.arguments.to_string() } })).collect();
    let finish = if calls.is_empty() { "stop" } else { "tool_calls" };
    let content =
        if reply.text.is_empty() && !calls.is_empty() { Value::Null } else { Value::String(reply.text.clone()) };
    if stream {
        let mut delta = json!({ "role": "assistant", "content": content });
        if !calls.is_empty() {
            delta["tool_calls"] = Value::Array(calls);
        }
        let chunk = json!({ "id": id, "object": "chat.completion.chunk", "created": created, "model": reply.model, "choices": [{ "index": 0, "delta": delta, "finish_reason": null }] });
        let done = json!({ "id": id, "object": "chat.completion.chunk", "created": created, "model": reply.model, "choices": [{ "index": 0, "delta": {}, "finish_reason": finish }], "usage": usage });
        return Response::new(200, "text/event-stream", format!("data: {chunk}\n\ndata: {done}\n\ndata: [DONE]\n\n"));
    }
    let mut message = json!({ "role": "assistant", "content": content });
    if !calls.is_empty() {
        message["tool_calls"] = Value::Array(
            calls
                .into_iter()
                .map(|mut c| {
                    c.as_object_mut().map(|o| o.remove("index"));
                    c
                })
                .collect(),
        );
    }
    let body = json!({ "id": id, "object": "chat.completion", "created": created, "model": reply.model, "choices": [{ "index": 0, "message": message, "finish_reason": finish }], "usage": usage });
    Response::new(200, "application/json", body.to_string())
}

fn to_anthropic(reply: &Reply, stream: bool) -> Response {
    let id = format!("msg_{}", random_id(16));
    let mut blocks = Vec::new();
    if !reply.text.is_empty() || reply.calls.is_empty() {
        blocks.push(json!({ "type": "text", "text": reply.text }));
    }
    for c in &reply.calls {
        blocks
            .push(json!({ "type": "tool_use", "id": format!("toolu_{}", c.id), "name": c.name, "input": c.arguments }));
    }
    let stop = if reply.calls.is_empty() { "end_turn" } else { "tool_use" };
    if stream {
        let mut events = vec![(
            "message_start",
            json!({ "type": "message_start", "message": { "id": id, "type": "message", "role": "assistant", "model": reply.model, "content": [], "stop_reason": null, "usage": { "input_tokens": reply.input_tokens, "output_tokens": 0 } } }),
        )];
        for (i, block) in blocks.iter().enumerate() {
            if block["type"] == "text" {
                events.push(("content_block_start", json!({ "type": "content_block_start", "index": i, "content_block": { "type": "text", "text": "" } })));
                events.push(("content_block_delta", json!({ "type": "content_block_delta", "index": i, "delta": { "type": "text_delta", "text": block["text"] } })));
            } else {
                events.push(("content_block_start", json!({ "type": "content_block_start", "index": i, "content_block": { "type": "tool_use", "id": block["id"], "name": block["name"], "input": {} } })));
                events.push(("content_block_delta", json!({ "type": "content_block_delta", "index": i, "delta": { "type": "input_json_delta", "partial_json": block["input"].to_string() } })));
            }
            events.push(("content_block_stop", json!({ "type": "content_block_stop", "index": i })));
        }
        events.push(("message_delta", json!({ "type": "message_delta", "delta": { "stop_reason": stop, "stop_sequence": null }, "usage": { "output_tokens": reply.output_tokens } })));
        events.push(("message_stop", json!({ "type": "message_stop" })));
        return sse(&events);
    }
    let message = json!({ "id": id, "type": "message", "role": "assistant", "model": reply.model, "content": blocks, "stop_reason": stop, "stop_sequence": null, "usage": { "input_tokens": reply.input_tokens, "output_tokens": reply.output_tokens } });
    Response::new(200, "application/json", message.to_string())
}

fn to_responses(reply: &Reply, stream: bool) -> Response {
    let id = format!("resp_{}", random_id(16));
    let mut items = Vec::new();
    if !reply.text.is_empty() || reply.calls.is_empty() {
        items.push(json!({ "id": format!("msg_{}", random_id(12)), "type": "message", "role": "assistant", "status": "completed", "content": [{ "type": "output_text", "text": reply.text, "annotations": [] }] }));
    }
    for c in &reply.calls {
        items.push(json!({ "id": format!("fc_{}", c.id), "type": "function_call", "status": "completed", "call_id": format!("call_{}", c.id), "name": c.name, "arguments": c.arguments.to_string() }));
    }
    let response = json!({ "id": id, "object": "response", "created_at": Utc::now().timestamp(), "status": "completed", "model": reply.model, "output": items, "usage": { "input_tokens": reply.input_tokens, "output_tokens": reply.output_tokens, "total_tokens": reply.input_tokens + reply.output_tokens } });
    if stream {
        let mut events = vec![(
            "response.created",
            json!({ "type": "response.created", "response": { "id": id, "object": "response", "status": "in_progress", "model": reply.model, "output": [] } }),
        )];
        for (i, item) in items.iter().enumerate() {
            events.push((
                "response.output_item.added",
                json!({ "type": "response.output_item.added", "output_index": i, "item": item }),
            ));
            if item["type"] == "message" {
                events.push(("response.output_text.delta", json!({ "type": "response.output_text.delta", "item_id": item["id"], "output_index": i, "content_index": 0, "delta": reply.text })));
            }
            events.push((
                "response.output_item.done",
                json!({ "type": "response.output_item.done", "output_index": i, "item": item }),
            ));
        }
        events.push(("response.completed", json!({ "type": "response.completed", "response": response })));
        return sse(&events);
    }
    Response::new(200, "application/json", response.to_string())
}

pub async fn serve(gateway: Arc<Gateway>, shutdown: impl std::future::Future<Output = ()>) -> Result<()> {
    let lan = gateway.lan();
    let address = SocketAddr::from((if lan { [0, 0, 0, 0] } else { [127, 0, 0, 1] }, gateway.port));
    let listener =
        tokio::net::TcpListener::bind(address).await.with_context(|| format!("cannot listen on {address}"))?;
    // With the local network on, other devices talk HTTPS with a certificate made for this computer.
    let tls = if lan {
        match lan_tls(&gateway.workspace) {
            Ok((config, _)) => Some(config),
            Err(error) => {
                // This computer still answers; other devices are told to use HTTPS, which works once it can be set up.
                eprintln!("the API cannot offer HTTPS to the local network: {error:#}");
                None
            }
        }
    } else {
        None
    };
    tokio::pin!(shutdown);
    let permits = Arc::new(tokio::sync::Semaphore::new(64));
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            _ = &mut shutdown => return Ok(()),
        };
        let Ok((mut stream, peer)) = accepted else { continue };
        // Devices on the local network only, and only with LAN on; the internet reaches the gateway through a tunnel.
        if !(peer.ip().is_loopback() || lan && crate::network::is_lan(peer.ip())) {
            continue;
        }
        let Ok(permit) = permits.clone().try_acquire_owned() else {
            let _ = stream.write_all(&error(429, "busy", "too many open requests").encode(false)).await;
            continue;
        };
        let gateway = gateway.clone();
        let tls = tls.clone();
        tokio::spawn(async move {
            let _permit = permit;
            // Other devices must use HTTPS: the key in each request would otherwise cross the Wi-Fi in clear text.
            // This computer (and the tunnel, which arrives from it) may use either.
            let mut first = [0u8; 1];
            let handshake =
                matches!(tokio::time::timeout(Duration::from_secs(20), stream.peek(&mut first)).await, Ok(Ok(1)))
                    && first[0] == 0x16;
            match (handshake, tls) {
                (true, Some(config)) => {
                    if let Ok(Ok(secure)) =
                        tokio::time::timeout(Duration::from_secs(20), netwrd::tls::accept(stream, config)).await
                    {
                        answer(&gateway, secure).await;
                    }
                }
                (false, _) if peer.ip().is_loopback() => answer(&gateway, stream).await,
                _ => {
                    let _ = stream
                        .write_all(
                            &error(
                                400,
                                "https_required",
                                "use https:// for this address; the certificate fingerprint is shown in Cascade",
                            )
                            .encode(false),
                        )
                        .await;
                    let _ = stream.shutdown().await;
                }
            }
        });
    }
}

/// Reads one request from a connection, answers it and closes the connection.
async fn answer<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(gateway: &Gateway, mut stream: S) {
    let request =
        match tokio::time::timeout(Duration::from_secs(20), read_request(&mut stream, MAX_HEAD, MAX_BODY)).await {
            Ok(Ok(request)) => request,
            _ => {
                let _ = stream.write_all(&error(400, "invalid_request_error", "bad request").encode(false)).await;
                return;
            }
        };
    if from_browser(&request) {
        let _ = stream.shutdown().await;
        return;
    }
    let response = gateway.handle_logged(request).await;
    let _ = tokio::time::timeout(Duration::from_secs(30), stream.write_all(&response.encode(false))).await;
    let _ = stream.shutdown().await;
}

const LAN_TLS_PURPOSE: &str = "gateway-lan-tls";

#[derive(Serialize, Deserialize)]
struct LanCertificate {
    address: String,
    certificate: String,
    key: String,
    fingerprint: String,
}

fn lan_tls_path(workspace: &Path) -> std::path::PathBuf {
    workspace.join(".cascade").join("gateway").join("lan-tls.sealed")
}

/// The gateway's certificate for the local network: made once for this computer's network address and kept sealed
/// in the vault, so its fingerprint stays the same until the address changes. Returns the server configuration
/// and the fingerprint clients pin.
pub fn lan_tls(workspace: &Path) -> Result<(Arc<netwrd::tls::ServerSettings>, String)> {
    let address = lan_address().context("this computer has no address on a local network")?;
    let key = crate::vault::master_key(workspace)?;
    let path = lan_tls_path(workspace);
    let kept = std::fs::read(&path)
        .ok()
        .and_then(|sealed| crate::vault::open(&key, LAN_TLS_PURPOSE, "lan", &sealed).ok())
        .and_then(|plain| serde_json::from_slice::<LanCertificate>(&plain).ok())
        .filter(|c| c.address == address.to_string());
    let certificate = match kept {
        Some(c) => c,
        None => {
            let (certificate, key_pem, fingerprint) = netwrd::tls::self_signed(
                "Cascade API",
                &["localhost"],
                &[address, std::net::IpAddr::from([127, 0, 0, 1])],
            )?;
            let fresh = LanCertificate { address: address.to_string(), certificate, key: key_pem, fingerprint };
            let plain = extras::zeroize::Zeroizing::new(serde_json::to_vec(&fresh)?);
            crate::config::write_atomic(&path, &crate::vault::seal(&key, LAN_TLS_PURPOSE, "lan", &plain)?)?;
            fresh
        }
    };
    let config = netwrd::tls::server_config(
        certificate.certificate.as_bytes(),
        certificate.key.as_bytes(),
        &[netwrd::tls::HTTP1],
    )?;
    Ok((config, certificate.fingerprint))
}

fn from_browser(request: &Request) -> bool {
    request.headers.contains_key("origin")
        || request.headers.contains_key("upgrade-insecure-requests")
        || request.headers.keys().any(|k| k.starts_with("sec-fetch-") || k.starts_with("sec-ch-ua"))
}

pub fn check_port(port: u16) -> Result<()> {
    if port < 1024 {
        bail!("choose a port from 1024 to 65535");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_calls_round_trip_through_every_shape() {
        let anthropic = json!({ "model": "m", "system": "be brief", "tools": [{ "name": "read", "description": "read a file", "input_schema": { "type": "object" } }],
            "messages": [{ "role": "user", "content": "open a.txt" }, { "role": "assistant", "content": [{ "type": "tool_use", "id": "t1", "name": "read", "input": { "path": "a.txt" } }] },
                { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t1", "content": "hello" }] }] });
        let chat = from_anthropic(&anthropic);
        assert_eq!(chat["tools"][0]["function"]["name"], "read");
        assert_eq!(chat["messages"][2]["tool_calls"][0]["function"]["arguments"], "{\"path\":\"a.txt\"}");
        assert_eq!(chat["messages"][3]["role"], "tool");
        let (text, calls) = split_calls(
            "Let me look.\n<tool_call>\n{\"name\": \"read\", \"arguments\": {\"path\": \"b.txt\"}}\n</tool_call>",
        );
        assert_eq!(text, "Let me look.");
        assert_eq!((calls[0].name.as_str(), calls[0].arguments["path"].as_str()), ("read", Some("b.txt")));
        let reply = Reply { model: "m".into(), text, calls, input_tokens: 1, output_tokens: 1 };
        let body: Value = serde_json::from_slice(&to_anthropic(&reply, false).body).unwrap();
        assert_eq!(
            (body["stop_reason"].as_str(), body["content"][1]["type"].as_str()),
            (Some("tool_use"), Some("tool_use"))
        );
        let body: Value = serde_json::from_slice(&to_responses(&reply, false).body).unwrap();
        assert_eq!(body["output"][1]["type"], "function_call");
        let body: Value = serde_json::from_slice(&to_chat(&reply, false).body).unwrap();
        assert_eq!(body["choices"][0]["finish_reason"], "tool_calls");
    }

    #[test]
    fn combined_models_are_checked_and_kept() {
        let dir = extras::tmp::tempdir().unwrap();
        let good = Router {
            name: " Always on ".into(),
            strategy: Strategy::Balance,
            members: vec!["local:a".into(), "openai:gpt".into()],
            timeout_secs: 60,
        };
        set_routers(dir.path(), std::slice::from_ref(&good)).unwrap();
        let kept = routers(dir.path());
        assert_eq!(
            (kept[0].name.as_str(), kept[0].strategy, kept[0].members.len()),
            ("Always on", Strategy::Balance, 2)
        );
        assert!(set_routers(dir.path(), &[good.clone(), good.clone()]).is_err());
        assert!(set_routers(dir.path(), &[Router { members: vec![], ..good.clone() }]).is_err());
        assert!(set_routers(dir.path(), &[Router { timeout_secs: 1, ..good }]).is_err());
    }
}
