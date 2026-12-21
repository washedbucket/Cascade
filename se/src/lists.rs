//! Filter lists: which ones are on, custom rules, and updates downloaded through the network policy.

use super::filters::{Category, Engine, SOURCES};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

pub const MAX_LIST_BYTES: usize = 48 * 1024 * 1024;
pub const MAX_CUSTOM_RULES: usize = 20_000;

fn directory(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("se").join("lists")
}

fn list_path(workspace: &Path, id: &str) -> PathBuf {
    directory(workspace).join(format!("{id}.txt.gz"))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct State {
    #[serde(default)]
    pub disabled: Vec<String>,
    #[serde(default)]
    pub enabled_extra: Vec<String>,
    #[serde(default)]
    pub updated: std::collections::BTreeMap<String, chrono::DateTime<chrono::Utc>>,
    #[serde(default)]
    pub custom_rules: Vec<String>,
    #[serde(default)]
    pub shield: Shield,
}

/// How hard a kind of blocking is: off, the usual lists, or the usual lists plus the stricter extras.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Off,
    #[default]
    Standard,
    Strict,
}

/// The page shield's choices, for every page the browsers open (search results have their own in `Settings`).
/// Strict ads also hides annoyances (cookie banners, pop-ups, newsletter boxes); strict trackers also blocks every
/// third-party ping and beacon, which are sent almost only to measure people.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shield {
    pub malware: bool,
    pub phishing: bool,
    pub ads: Level,
    pub trackers: Level,
    /// Element hiding from the lists' cosmetic (`##`) rules.
    pub cosmetic: bool,
    /// Canvas, WebGL, audio and hardware noise so sites cannot fingerprint the browser.
    pub fingerprint: bool,
}

impl Default for Shield {
    fn default() -> Self {
        Self {
            malware: true,
            phishing: true,
            ads: Level::Standard,
            trackers: Level::Standard,
            cosmetic: true,
            fingerprint: true,
        }
    }
}

impl Shield {
    /// Whether a list match of `category` should block.
    pub fn blocks(&self, category: Category) -> bool {
        match category {
            Category::Malware => self.malware,
            Category::Phishing => self.phishing,
            Category::Ads => self.ads != Level::Off,
            Category::Annoyances => self.ads == Level::Strict,
            Category::Trackers => self.trackers != Level::Off,
            _ => true,
        }
    }
}

static SHIELD: extras::fs::FileMemo<Shield> = extras::fs::FileMemo::new();

/// The shield's choices, read once per change of the state file (it is asked on every request).
pub fn shield(workspace: &Path) -> Shield {
    let path = state_path(workspace);
    SHIELD.get(&path, || state(workspace).shield)
}

/// Saves the shield's choices; strict ads turns the annoyance lists on, anything else turns them off.
pub fn set_shield(workspace: &Path, shield: Shield) -> Result<()> {
    let mut state = state(workspace);
    state.shield = shield;
    for source in SOURCES.iter().filter(|s| s.category == Category::Annoyances) {
        state.disabled.retain(|d| d != source.id);
        state.enabled_extra.retain(|e| e != source.id);
        match (source.default, shield.ads == Level::Strict) {
            (true, false) => state.disabled.push(source.id.into()),
            (false, true) => state.enabled_extra.push(source.id.into()),
            _ => {}
        }
    }
    save_state(workspace, &state)?;
    rebuild(workspace);
    Ok(())
}

fn state_path(workspace: &Path) -> PathBuf {
    directory(workspace).join("state.json")
}

pub fn state(workspace: &Path) -> State {
    std::fs::read(state_path(workspace)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_state(workspace: &Path, state: &State) -> Result<()> {
    std::fs::create_dir_all(directory(workspace))?;
    extras::fs::write_atomic(&state_path(workspace), &serde_json::to_vec_pretty(state)?)
}

pub fn enabled(state: &State, id: &str) -> bool {
    SOURCES.iter().any(|s| {
        s.id == id
            && ((s.default && !state.disabled.iter().any(|d| d == id)) || state.enabled_extra.iter().any(|e| e == id))
    })
}

pub fn set_enabled(workspace: &Path, id: &str, on: bool) -> Result<()> {
    let source = SOURCES.iter().find(|s| s.id == id).with_context(|| format!("unknown filter list {id}"))?;
    let mut state = state(workspace);
    state.disabled.retain(|d| d != id);
    state.enabled_extra.retain(|e| e != id);
    match (source.default, on) {
        (true, false) => state.disabled.push(id.into()),
        (false, true) => state.enabled_extra.push(id.into()),
        _ => {}
    }
    save_state(workspace, &state)?;
    rebuild(workspace);
    Ok(())
}

pub fn set_custom_rules(workspace: &Path, rules: &str) -> Result<()> {
    let lines: Vec<String> = rules.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
    ensure!(lines.len() <= MAX_CUSTOM_RULES, "at most {MAX_CUSTOM_RULES} custom rules");
    ensure!(
        lines.iter().all(|l| l.len() <= 2048 && !l.chars().any(|c| c.is_control())),
        "a custom rule is too long or contains control characters"
    );
    let mut state = state(workspace);
    state.custom_rules = lines;
    save_state(workspace, &state)?;
    rebuild(workspace);
    Ok(())
}

fn compress(text: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = extras::flate::write::GzEncoder::new(Vec::new(), extras::flate::Compression::best());
    encoder.write_all(text)?;
    Ok(encoder.finish()?)
}

fn decompress(bytes: &[u8]) -> Result<String> {
    let mut out = String::new();
    extras::flate::read::GzDecoder::new(bytes).take(MAX_LIST_BYTES as u64 + 1).read_to_string(&mut out)?;
    ensure!(out.len() <= MAX_LIST_BYTES, "the filter list is larger than the safety limit");
    Ok(out)
}

/// Cascade's own lists, part of the program, so blocking works on first start and offline.
pub fn bundled(id: &str) -> Option<&'static str> {
    match id {
        "cascade-ads" => Some(include_str!("../lists/cascade-ads.txt")),
        "cascade-trackers" => Some(include_str!("../lists/cascade-trackers.txt")),
        "cascade-malware" => Some(include_str!("../lists/cascade-malware.txt")),
        "cascade-phishing" => Some(include_str!("../lists/cascade-phishing.txt")),
        "cascade-annoyances" => Some(include_str!("../lists/cascade-annoyances.txt")),
        _ => None,
    }
}

/// The names in `!#include name` lines, when they name a file beside the list (no paths, no other hosts).
fn includes(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.strip_prefix("!#include "))
        .map(str::trim)
        .filter(|name| {
            !name.is_empty()
                && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
                && !name.starts_with('.')
        })
        .map(str::to_string)
        .collect()
}

/// Keeps the parts of `!#if ... !#else ... !#endif` blocks meant for a Chromium-based browser and drops the rest,
/// as uBlock does; unknown conditions read as false.
pub fn preprocess(text: &str) -> String {
    fn truth(token: &str) -> bool {
        let (negated, name) = match token.trim().strip_prefix('!') {
            Some(rest) => (true, rest.trim()),
            None => (false, token.trim()),
        };
        let value = matches!(name, "env_chromium" | "cap_html_filtering" | "cap_user_stylesheet" | "env_mv3" | "true");
        value != negated
    }
    fn condition(expr: &str) -> bool {
        expr.split("||").any(|all| all.split("&&").all(truth))
    }
    let mut out = String::with_capacity(text.len());
    // Each open block: whether its current branch is kept.
    let mut stack: Vec<bool> = Vec::new();
    for line in text.lines() {
        let keep = stack.iter().all(|k| *k);
        if let Some(expr) = line.strip_prefix("!#if ") {
            stack.push(condition(expr.trim_matches(|c| c == '(' || c == ')' || c == ' ')));
        } else if line.starts_with("!#else") {
            if let Some(top) = stack.last_mut() {
                *top = !*top;
            }
        } else if line.starts_with("!#endif") {
            stack.pop();
        } else if keep {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

pub fn store(workspace: &Path, id: &str, text: &str) -> Result<()> {
    ensure!(SOURCES.iter().any(|s| s.id == id), "unknown filter list {id}");
    ensure!(text.len() <= MAX_LIST_BYTES, "the filter list is larger than the safety limit");
    std::fs::create_dir_all(directory(workspace))?;
    extras::fs::write_atomic(&list_path(workspace, id), &compress(text.as_bytes())?)?;
    let mut state = state(workspace);
    state.updated.insert(id.into(), chrono::Utc::now());
    save_state(workspace, &state)
}

#[derive(Debug, Clone, Serialize)]
pub struct Update {
    pub id: String,
    pub ok: bool,
    pub bytes: usize,
    pub error: Option<String>,
}

pub async fn update(workspace: &Path) -> Vec<Update> {
    let state = state(workspace);
    let policy = match netwrd::load(workspace) {
        Ok(policy) => policy,
        Err(error) => return vec![Update { id: "*".into(), ok: false, bytes: 0, error: Some(format!("{error:#}")) }],
    };
    let wanted: Vec<_> = SOURCES.iter().filter(|s| !s.url.is_empty() && enabled(&state, s.id)).collect();
    let tasks = wanted.iter().map(|source| {
        let policy = policy.clone();
        async move {
            let result: Result<String> = async {
                let url = netwrd::compat::Url::parse(source.url)?;
                netwrd::check_url(&policy, &url, netwrd::Destination::Public)?;
                let response = netwrd::client(netwrd::Destination::Public)
                    .get(url.clone())
                    .timeout(std::time::Duration::from_secs(90))
                    .send()
                    .await?;
                let body = netwrd::read_limited(netwrd::ensure_success(response).await?, MAX_LIST_BYTES).await?;
                let mut text = String::from_utf8_lossy(&body).into_owned();
                // uBlock's lists are split into files named by `!#include`, beside the list itself; one level deep.
                for name in includes(&text) {
                    let part = url.join(&name)?;
                    netwrd::check_url(&policy, &part, netwrd::Destination::Public)?;
                    let response = netwrd::client(netwrd::Destination::Public)
                        .get(part)
                        .timeout(std::time::Duration::from_secs(90))
                        .send()
                        .await?;
                    let body = netwrd::read_limited(netwrd::ensure_success(response).await?, MAX_LIST_BYTES).await?;
                    text = text.replacen(&format!("!#include {name}"), &String::from_utf8_lossy(&body), 1);
                    ensure!(text.len() <= MAX_LIST_BYTES, "the filter list is larger than the safety limit");
                }
                Ok(text)
            }
            .await;
            (source.id, result)
        }
    });
    let mut out = Vec::new();
    for (id, result) in futures_util::future::join_all(tasks).await {
        match result.and_then(|text| store(workspace, id, &text).map(|_| text.len())) {
            Ok(bytes) => out.push(Update { id: id.into(), ok: true, bytes, error: None }),
            Err(error) => out.push(Update { id: id.into(), ok: false, bytes: 0, error: Some(format!("{error:#}")) }),
        }
    }
    // The popularity ranking behind "skip the most popular sites" is refreshed with the lists; without it that
    // setting has nothing to compare against and hides nothing.
    match super::popular::update(workspace).await {
        Ok(sites) => out.push(Update { id: "popular".into(), ok: true, bytes: sites * 8, error: None }),
        Err(error) => out.push(Update { id: "popular".into(), ok: false, bytes: 0, error: Some(format!("{error:#}")) }),
    }
    rebuild(workspace);
    out
}

pub fn build(workspace: &Path) -> Engine {
    let state = state(workspace);
    let mut engine = Engine::new();
    for source in SOURCES.iter().filter(|s| enabled(&state, s.id)) {
        let downloaded = || std::fs::read(list_path(workspace, source.id)).ok().and_then(|b| decompress(&b).ok());
        if let Some(text) = downloaded().or_else(|| bundled(source.id).map(str::to_string)) {
            engine.load(&preprocess(&text), source.category);
        }
    }
    for rule in &state.custom_rules {
        engine.add_line(rule, Category::Custom);
    }
    for site in super::settings(workspace).blocked_sites {
        engine.add_line(&format!("||{site}^"), Category::Custom);
    }
    engine
}

type Shared = (PathBuf, Arc<Engine>);

static SHARED: RwLock<Option<Shared>> = RwLock::new(None);
static BUILDING: Mutex<()> = Mutex::new(());

pub fn engine(workspace: &Path) -> Arc<Engine> {
    if let Some((path, engine)) = SHARED.read().unwrap_or_else(|e| e.into_inner()).as_ref()
        && path == workspace
    {
        return engine.clone();
    }
    let _guard = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((path, engine)) = SHARED.read().unwrap_or_else(|e| e.into_inner()).as_ref()
        && path == workspace
    {
        return engine.clone();
    }
    let built = Arc::new(build(workspace));
    *SHARED.write().unwrap_or_else(|e| e.into_inner()) = Some((workspace.to_path_buf(), built.clone()));
    built
}

pub fn warm(workspace: &Path) {
    if SHARED.read().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(path, _)| path == workspace) {
        return;
    }
    let workspace = workspace.to_path_buf();
    let _ = std::thread::Builder::new().name("cascade-filters".into()).spawn(move || {
        engine(&workspace);
    });
}

pub fn rebuild(workspace: &Path) {
    let mut shared = SHARED.write().unwrap_or_else(|e| e.into_inner());
    if shared.as_ref().is_some_and(|(path, _)| path == workspace) {
        *shared = None;
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ListStatus {
    pub id: &'static str,
    pub name: &'static str,
    pub category: Category,
    pub enabled: bool,
    /// Part of the program, so there is nothing to download.
    pub bundled: bool,
    pub updated: Option<chrono::DateTime<chrono::Utc>>,
    pub stored_bytes: u64,
}

pub fn status(workspace: &Path) -> Vec<ListStatus> {
    let state = state(workspace);
    SOURCES
        .iter()
        .map(|s| ListStatus {
            id: s.id,
            name: s.name,
            category: s.category,
            enabled: enabled(&state, s.id),
            bundled: s.url.is_empty(),
            updated: state.updated.get(s.id).copied(),
            stored_bytes: std::fs::metadata(list_path(workspace, s.id)).map(|m| m.len()).unwrap_or(0),
        })
        .collect()
}
