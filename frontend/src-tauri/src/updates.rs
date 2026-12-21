//! Checking for, verifying and installing updates of the desktop app, with signature checks and a choice of versions.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

pub const UPDATE_EVENT: &str = "cascade://update";
const KEEP_VERSIONS: usize = 3;
const MAX_INSTALLER_BYTES: usize = 512 << 20;
const MAX_HISTORY_BYTES: usize = 1 << 20;
const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub pubkey: String,
    #[serde(default)]
    pub history: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Available {
    pub current: String,
    pub version: String,
    pub notes: Option<String>,
    pub date: Option<String>,
    pub download: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    #[serde(default)]
    pub url: String,
    pub signature: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Version {
    pub version: String,
    pub notes: Option<String>,
    pub date: Option<String>,
    pub kept: bool,
    pub online: bool,
    pub current: bool,
}

#[derive(Deserialize)]
struct History {
    releases: Vec<Release>,
}

#[derive(Default)]
pub struct Pending(Mutex<Option<Update>>);

fn path() -> PathBuf {
    cascade_cli::config::root().join("updates.json")
}

fn archive() -> PathBuf {
    cascade_cli::config::root().join("updates").join("archive")
}

/// The signing key and update address a release build carries (`CASCADE_UPDATE_PUBKEY` and
/// `CASCADE_UPDATE_ENDPOINT` at build time). When present they win over `updates.json`: that file lives in the data
/// folder, and a key anyone who can write the file may replace would let them hand Cascade their own installer.
const BUILT_IN_PUBKEY: Option<&str> = option_env!("CASCADE_UPDATE_PUBKEY");
const BUILT_IN_ENDPOINT: Option<&str> = option_env!("CASCADE_UPDATE_ENDPOINT");

fn built_in(value: Option<&'static str>) -> Option<&'static str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

fn load() -> Settings {
    let mut settings: Settings =
        std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if let Some(key) = built_in(BUILT_IN_PUBKEY) {
        settings.pubkey = key.to_string();
    }
    if let Some(endpoint) = built_in(BUILT_IN_ENDPOINT) {
        settings.endpoint = endpoint.to_string();
    }
    settings
}

fn workspace() -> Result<PathBuf, String> {
    crate::turns::workspace().map_err(|e| format!("{e:#}"))
}

fn allowed(url: &Url) -> Result<(), String> {
    if url.scheme() != "https" {
        return Err("updates are only fetched over HTTPS".into());
    }
    // Tauri hands over its own `Url`; the network policy reads ours.
    let url = url::Url::parse(url.as_str()).map_err(|e| e.to_string())?;
    let policy = cascade_cli::network::load(&workspace()?).map_err(|e| format!("{e:#}"))?;
    cascade_cli::network::check_url(&policy, &url, cascade_cli::network::Destination::Public)
        .map_err(|e| format!("{e:#}"))
}

fn https_address(value: &str, what: &str) -> Result<String, String> {
    let value = value.trim().to_string();
    if !value.is_empty() {
        let url = Url::parse(&value).map_err(|e| e.to_string())?;
        if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
            return Err(format!("the {what} must be HTTPS without credentials"));
        }
    }
    Ok(value)
}

fn valid_version(version: &str) -> Result<(), String> {
    if version.is_empty()
        || version.len() > 64
        || !version.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
    {
        return Err("invalid version".into());
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn update_settings() -> Settings {
    load()
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn update_save(endpoint: String, pubkey: String, history: Option<String>) -> Result<Settings, String> {
    let endpoint = https_address(&endpoint, "update address")?;
    let history = https_address(history.as_deref().unwrap_or(""), "release history address")?;
    let pubkey = pubkey.trim().to_string();
    if !pubkey.is_empty()
        && (pubkey.len() > 1024
            || !pubkey.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')))
    {
        return Err("the public key must be the base64 key printed by the Tauri signer".into());
    }
    if built_in(BUILT_IN_PUBKEY).is_some_and(|key| !pubkey.is_empty() && pubkey != key) {
        return Err("this build carries its own update signing key, which cannot be changed".into());
    }
    let settings = Settings { endpoint, pubkey, history };
    cascade_cli::config::write_atomic(&path(), &serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{e:#}"))?;
    Ok(load())
}

async fn check(app: &AppHandle, pending: &Pending) -> Result<Option<Available>, String> {
    cascade_cli::features::require(&workspace()?, "app.updates").map_err(|e| format!("{e:#}"))?;
    let settings = load();
    if settings.endpoint.is_empty() || settings.pubkey.is_empty() {
        return Err("set the update address and its signing public key first".into());
    }
    let endpoint = Url::parse(&settings.endpoint).map_err(|e| e.to_string())?;
    allowed(&endpoint)?;
    let updater = app
        .updater_builder()
        .pubkey(settings.pubkey)
        .endpoints(vec![endpoint])
        .map_err(|e| e.to_string())?
        .build()
        .map_err(|e| e.to_string())?;
    let found = updater.check().await.map_err(|e| e.to_string())?;
    let Some(update) = found else {
        *pending.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return Ok(None);
    };
    allowed(&update.download_url)?;
    let available = Available {
        current: update.current_version.clone(),
        version: update.version.clone(),
        notes: update.body.clone(),
        date: update.date.clone().map(|d| d.to_string()),
        download: update.download_url.to_string(),
    };
    *pending.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(update);
    Ok(Some(available))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_check(app: AppHandle, pending: State<'_, Pending>) -> Result<Option<Available>, String> {
    check(&app, &pending).await
}

fn keep(
    version: &str,
    signature: &str,
    notes: Option<String>,
    date: Option<String>,
    bytes: &[u8],
) -> Result<(), String> {
    valid_version(version)?;
    let folder = archive().join(version);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    cascade_cli::config::write_atomic(&folder.join("installer.bin"), bytes).map_err(|e| format!("{e:#}"))?;
    let release =
        Release { version: version.to_string(), url: String::new(), signature: signature.to_string(), notes, date };
    cascade_cli::config::write_atomic(
        &folder.join("release.json"),
        &serde_json::to_vec_pretty(&release).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("{e:#}"))?;
    let mut kept: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(archive())
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    kept.sort();
    while kept.len() > KEEP_VERSIONS {
        let (_, old) = kept.remove(0);
        let _ = std::fs::remove_dir_all(old);
    }
    Ok(())
}

fn kept() -> Vec<Release> {
    let Ok(entries) = std::fs::read_dir(archive()) else { return Vec::new() };
    entries
        .filter_map(|e| e.ok())
        .filter_map(|e| std::fs::read(e.path().join("release.json")).ok())
        .filter_map(|b| serde_json::from_slice::<Release>(&b).ok())
        .filter(|r| valid_version(&r.version).is_ok())
        .collect()
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_install(app: AppHandle, pending: State<'_, Pending>, version: String) -> Result<(), String> {
    let update = pending.0.lock().unwrap_or_else(|e| e.into_inner()).take().ok_or("check for updates first")?;
    if update.version != version {
        return Err(format!("the update found was {}, not {version}; check again", update.version));
    }
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    let _ = keep(
        &update.version,
        &update.signature,
        update.body.clone(),
        update.date.clone().map(|d| d.to_string()),
        &bytes,
    );
    crate::toolkit::shutdown(&app);
    update.install(bytes).map_err(|e| e.to_string())?;
    app.restart();
}

async fn fetch(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let mut target = Url::parse(url).map_err(|e| e.to_string())?;
    for _ in 0..=MAX_REDIRECTS {
        allowed(&target)?;
        let response = cascade_cli::network::client(cascade_cli::network::Destination::Public)
            .get(target.as_str())
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if response.status().is_redirection() {
            let location =
                response.headers().get("location").and_then(|v| v.to_str().ok()).ok_or("a redirect had no location")?;
            target = target.join(location).map_err(|e| e.to_string())?;
            continue;
        }
        let response = cascade_cli::network::ensure_success(response).await.map_err(|e| format!("{e:#}"))?;
        return cascade_cli::network::read_limited(response, limit).await.map_err(|e| format!("{e:#}"));
    }
    Err("too many redirects".into())
}

async fn online(settings: &Settings) -> Result<Vec<Release>, String> {
    if settings.history.is_empty() {
        return Ok(Vec::new());
    }
    cascade_cli::features::require(&workspace()?, "app.updates").map_err(|e| format!("{e:#}"))?;
    let bytes = fetch(&settings.history, MAX_HISTORY_BYTES).await?;
    let history: History =
        serde_json::from_slice(&bytes).map_err(|e| format!("the release history is not valid: {e}"))?;
    Ok(history
        .releases
        .into_iter()
        .filter(|r| valid_version(&r.version).is_ok() && r.url.starts_with("https://"))
        .collect())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_versions(app: AppHandle, include_online: bool) -> Result<Vec<Version>, String> {
    let current = app.package_info().version.to_string();
    let settings = load();
    let local = kept();
    let remote = if include_online { online(&settings).await? } else { Vec::new() };
    let mut out: Vec<Version> = Vec::new();
    for release in local.iter().chain(remote.iter()) {
        let kept = local.iter().any(|r| r.version == release.version);
        let online = remote.iter().any(|r| r.version == release.version);
        if out.iter().any(|v| v.version == release.version) {
            continue;
        }
        out.push(Version {
            version: release.version.clone(),
            notes: release.notes.clone(),
            date: release.date.clone(),
            kept,
            online,
            current: release.version == current,
        });
    }
    out.sort_by(|a, b| compare(&b.version, &a.version));
    Ok(out)
}

fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |v: &str| v.split(['.', '-', '+']).map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(a).cmp(&parts(b))
}

pub fn verify(bytes: &[u8], signature: &str, pubkey: &str, version: &str) -> Result<(), String> {
    let decode = |value: &str| cascade_cli::api::base64_decode(value).ok().and_then(|b| String::from_utf8(b).ok());
    let key = decode(pubkey).ok_or("the update public key is not valid")?;
    let signature = decode(signature).ok_or("the release signature is not valid")?;
    let signed = minisign(bytes, &key, &signature)?;
    let signed =
        signed.split('\t').find_map(|f| f.strip_prefix("version:")).ok_or("the signature does not name a version")?;
    if signed.trim_start_matches('v') != version.trim_start_matches('v') {
        return Err(format!("the installer was signed for {signed}, not {version}"));
    }
    Ok(())
}

/// Checks a minisign signature (text files as `minisign` writes them) and returns its trusted comment.
/// Accepts prehashed (`ED`, BLAKE2b-512) and legacy (`Ed`) signatures, like `minisign -V`.
fn minisign(bytes: &[u8], key: &str, signature: &str) -> Result<String, String> {
    let payload = |text: &str| {
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("untrusted comment:"))
            .map(String::from)
            .collect::<Vec<_>>()
    };
    let key = payload(key)
        .first()
        .and_then(|l| cascade_cli::api::base64_decode(l).ok())
        .filter(|k| k.len() == 42 && k.starts_with(b"Ed"))
        .ok_or("the update public key is not valid")?;
    let lines = payload(signature);
    let bad = || "the release signature is not valid".to_string();
    let [body, trusted, global] = &lines[..] else { return Err(bad()) };
    let body = cascade_cli::api::base64_decode(body).map_err(|_| bad())?;
    let trusted = trusted.strip_prefix("trusted comment: ").ok_or_else(bad)?;
    let global = cascade_cli::api::base64_decode(global).map_err(|_| bad())?;
    if body.len() != 74 || global.len() != 64 {
        return Err(bad());
    }
    if body[2..10] != key[2..10] {
        return Err("the release was signed with a different key".into());
    }
    let ok = match &body[..2] {
        b"ED" => extras::ed25519::verify(&key[10..], &extras::blake2b::blake2b_512(bytes), &body[10..]),
        b"Ed" => extras::ed25519::verify(&key[10..], bytes, &body[10..]),
        _ => return Err(bad()),
    };
    let mut comment = body[10..].to_vec();
    comment.extend_from_slice(trusted.as_bytes());
    if !ok || !extras::ed25519::verify(&key[10..], &comment, &global) {
        return Err("the installer does not match its signature".into());
    }
    Ok(trusted.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_rollback(app: AppHandle, version: String) -> Result<(), String> {
    valid_version(&version)?;
    if version == app.package_info().version {
        return Err("that version is already installed".into());
    }
    let settings = load();
    if settings.pubkey.is_empty() {
        return Err("set the update signing public key first".into());
    }
    let (bytes, signature) = match kept().into_iter().find(|r| r.version == version) {
        Some(release) => (
            std::fs::read(archive().join(&version).join("installer.bin")).map_err(|e| e.to_string())?,
            release.signature,
        ),
        None => {
            let release = online(&settings)
                .await?
                .into_iter()
                .find(|r| r.version == version)
                .ok_or("that version is not kept on this computer or listed in the release history")?;
            (fetch(&release.url, MAX_INSTALLER_BYTES).await?, release.signature)
        }
    };
    verify(&bytes, &signature, &settings.pubkey, &version)?;
    run_installer(&app, &version, &bytes)
}

#[cfg(windows)]
fn run_installer(app: &AppHandle, version: &str, bytes: &[u8]) -> Result<(), String> {
    if !bytes.starts_with(b"MZ") {
        return Err("only installer programs can be reinstalled; this release is packed in an archive".into());
    }
    let target = std::env::temp_dir().join(format!("cascade-{version}-setup.exe"));
    std::fs::write(&target, bytes).map_err(|e| e.to_string())?;
    crate::toolkit::shutdown(app);
    std::process::Command::new(&target)
        .args(["/P", "/UPDATE", "/R"])
        .spawn()
        .map_err(|e| format!("the installer could not start: {e}"))?;
    app.exit(0);
    Ok(())
}

#[cfg(not(windows))]
fn run_installer(_app: &AppHandle, _version: &str, _bytes: &[u8]) -> Result<(), String> {
    Err("going back to an earlier version is available in the Windows build".into())
}

pub fn manage(app: &tauri::App) {
    app.manage(Pending::default());
}

pub fn check_on_launch(app: &AppHandle) {
    let enabled = workspace().map(|w| cascade_cli::features::enabled(&w, "app.updates")).unwrap_or(false);
    let settings = load();
    if !enabled || settings.endpoint.is_empty() || settings.pubkey.is_empty() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let pending = app.state::<Pending>();
        if let Ok(Some(available)) = check(&app, &pending).await {
            let _ = app.emit(UPDATE_EVENT, available);
        }
    });
}

/// lwlaf:begin
/// This module's commands on LwLaF, called the same way the frontend calls them through Tauri.
///
/// Note:
///
/// lwlaf:end
pub(crate) fn lwlaf_commands(builder: lwlaf::Builder) -> lwlaf::Builder {
    use crate::host;
    builder.command("update_settings", |_args, _app| host::json(update_settings())).command(
        "update_save",
        |args, _app| {
            host::reply(update_save(
                host::arg::<String>(&args, "endpoint")?,
                host::arg::<String>(&args, "pubkey")?,
                host::arg::<Option<String>>(&args, "history")?,
            ))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::verify;
    use cascade_cli::api::base64;
    use extras::ed25519;

    fn signed(seed: u8, data: &[u8], trusted: &str) -> (String, String) {
        let seed = [seed; 32];
        let id = [3u8; 8];
        let mut public = b"Ed".to_vec();
        public.extend(id);
        public.extend(ed25519::public_key(&seed));
        let signature = ed25519::sign(&seed, &extras::blake2b::blake2b_512(data));
        let mut body = b"ED".to_vec();
        body.extend(id);
        body.extend(signature);
        let mut global = signature.to_vec();
        global.extend(trusted.as_bytes());
        let global = ed25519::sign(&seed, &global);
        let key = format!("untrusted comment: test key\n{}\n", base64(&public));
        let sig =
            format!("untrusted comment: test\n{}\ntrusted comment: {trusted}\n{}\n", base64(&body), base64(&global));
        (base64(key.as_bytes()), base64(sig.as_bytes()))
    }

    #[test]
    fn only_a_signed_installer_for_the_named_version_is_accepted() {
        let data = b"MZ installer bytes";
        let (key, sig) = signed(7, data, "timestamp:1\tfile:setup.exe\tversion:0.2.0");
        assert!(verify(data, &sig, &key, "0.2.0").is_ok());
        assert!(verify(data, &sig, &key, "v0.2.0").is_ok());
        assert!(verify(b"MZ installer bytez", &sig, &key, "0.2.0").is_err());
        assert!(verify(data, &sig, &key, "0.1.0").unwrap_err().contains("signed for 0.2.0"));
        let (_, forged) = signed(9, data, "timestamp:2\tversion:0.2.0");
        assert!(verify(data, &forged, &key, "0.2.0").is_err());
        assert!(verify(data, "not base64!", &key, "0.2.0").is_err());
        let (key, sig) = signed(7, data, "timestamp:1\tfile:setup.exe");
        assert!(verify(data, &sig, &key, "0.2.0").unwrap_err().contains("does not name a version"));
    }
}
