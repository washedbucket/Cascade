//! The browser's own data: bookmarks, history, the self-learning address bar that suggests pages and things Cascade
//! remembers, and saved logins sealed in the vault.

use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Utc};
use extras::zeroize::Zeroizing;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use url::Url;

const PURPOSE: &str = "browsing";
const MAX_STORE: u64 = 64 << 20;
const MAX_BOOKMARKS: usize = 50_000;
const MAX_HISTORY: usize = 20_000;
const MAX_LOGINS: usize = 10_000;
const MAX_STYLE: usize = 64 * 1024;
const MAX_TEXT: usize = 2000;

static LOCK: Mutex<()> = Mutex::new(());

fn dir(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("browser")
}

fn load<T: DeserializeOwned + Default>(workspace: &Path, name: &str) -> Result<T> {
    let path = dir(workspace).join(name);
    if !path.exists() {
        return Ok(T::default());
    }
    let key = crate::vault::master_key(workspace)?;
    let bytes = crate::vault::open(&key, PURPOSE, name, &crate::vault::read_bounded(&path, MAX_STORE)?)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn save<T: Serialize>(workspace: &Path, name: &str, value: &T) -> Result<()> {
    std::fs::create_dir_all(dir(workspace))?;
    let key = crate::vault::master_key(workspace)?;
    let plain = Zeroizing::new(serde_json::to_vec(value)?);
    crate::config::write_atomic(&dir(workspace).join(name), &crate::vault::seal(&key, PURPOSE, name, &plain)?)
}

fn clean(text: &str, limit: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(limit).collect::<String>().trim().to_string()
}

fn web_url(raw: &str) -> Result<String> {
    let url = Url::parse(raw.trim()).with_context(|| format!("{} is not a web address", raw.trim()))?;
    ensure!(matches!(url.scheme(), "http" | "https"), "only web addresses can be saved");
    ensure!(url.username().is_empty() && url.password().is_none(), "addresses with passwords in them are not saved");
    Ok(url.to_string())
}

fn new_id() -> Result<String> {
    Ok(crate::vault::random_bytes::<8>()?.iter().map(|b| format!("{b:02x}")).collect())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub id: String,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub folder: String,
    pub added: DateTime<Utc>,
}

pub fn bookmarks(workspace: &Path) -> Result<Vec<Bookmark>> {
    load(workspace, "bookmarks")
}

pub fn bookmark(workspace: &Path, title: &str, url: &str, folder: &str) -> Result<Vec<Bookmark>> {
    let url = web_url(url)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = bookmarks(workspace)?;
    if let Some(existing) = list.iter_mut().find(|b| b.url == url) {
        existing.title = clean(title, 300);
        existing.folder = clean(folder, 200);
    } else {
        ensure!(list.len() < MAX_BOOKMARKS, "Cascade keeps at most {MAX_BOOKMARKS} bookmarks");
        list.push(Bookmark {
            id: new_id()?,
            title: clean(if title.trim().is_empty() { &url } else { title }, 300),
            url,
            folder: clean(folder, 200),
            added: Utc::now(),
        });
    }
    save(workspace, "bookmarks", &list)?;
    Ok(list)
}

pub fn unbookmark(workspace: &Path, id: &str) -> Result<Vec<Bookmark>> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = bookmarks(workspace)?;
    list.retain(|b| b.id != id);
    save(workspace, "bookmarks", &list)?;
    Ok(list)
}

fn merge_bookmarks(workspace: &Path, found: Vec<(String, String, String)>) -> Result<usize> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = bookmarks(workspace)?;
    let mut added = 0;
    for (title, url, folder) in found {
        let Ok(url) = web_url(&url) else { continue };
        if list.len() >= MAX_BOOKMARKS || list.iter().any(|b| b.url == url) {
            continue;
        }
        list.push(Bookmark {
            id: new_id()?,
            title: clean(if title.trim().is_empty() { &url } else { &title }, 300),
            url,
            folder: clean(&folder, 200),
            added: Utc::now(),
        });
        added += 1;
    }
    save(workspace, "bookmarks", &list)?;
    Ok(added)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Visit {
    pub url: String,
    pub title: String,
    pub visits: u32,
    pub last: DateTime<Utc>,
}

pub fn remember(workspace: &Path, url: &str, title: &str) -> Result<()> {
    let Ok(url) = web_url(url) else { return Ok(()) };
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list: Vec<Visit> = load(workspace, "history")?;
    match list.iter_mut().find(|v| v.url == url) {
        Some(visit) => {
            visit.visits = visit.visits.saturating_add(1);
            visit.last = Utc::now();
            if !title.trim().is_empty() {
                visit.title = clean(title, 300);
            }
        }
        None => list.push(Visit { url, title: clean(title, 300), visits: 1, last: Utc::now() }),
    }
    if list.len() > MAX_HISTORY {
        list.sort_by_key(|v| std::cmp::Reverse(v.last));
        list.truncate(MAX_HISTORY);
    }
    save(workspace, "history", &list)
}

pub fn history(workspace: &Path, query: &str, limit: usize) -> Result<Vec<Visit>> {
    let mut list: Vec<Visit> = load(workspace, "history")?;
    let needle = query.trim().to_lowercase();
    if !needle.is_empty() {
        list.retain(|v| v.url.to_lowercase().contains(&needle) || v.title.to_lowercase().contains(&needle));
    }
    list.sort_by_key(|v| std::cmp::Reverse(v.last));
    list.truncate(limit.clamp(1, 2000));
    Ok(list)
}

pub fn forget(workspace: &Path, hours: Option<u32>, url: Option<&str>) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list: Vec<Visit> = load(workspace, "history")?;
    match (hours, url) {
        (_, Some(url)) => list.retain(|v| v.url != url),
        (Some(hours), None) => {
            let since = Utc::now() - chrono::Duration::hours(hours as i64);
            list.retain(|v| v.last < since);
        }
        (None, None) => list.clear(),
    }
    save(workspace, "history", &list)
}

pub fn suggest(workspace: &Path, typed: &str) -> Result<Vec<(String, String)>> {
    let needle = typed.trim().to_lowercase();
    if needle.len() < 2 {
        return Ok(Vec::new());
    }
    let mut out: Vec<(String, String, f64)> = Vec::new();
    for b in bookmarks(workspace)? {
        if b.url.to_lowercase().contains(&needle) || b.title.to_lowercase().contains(&needle) {
            out.push((b.title, b.url, 1000.0));
        }
    }
    let visits: Vec<Visit> = load(workspace, "history")?;
    for v in visits {
        if out.iter().any(|o| o.1 == v.url) {
            continue;
        }
        if v.url.to_lowercase().contains(&needle) || v.title.to_lowercase().contains(&needle) {
            let age = (Utc::now() - v.last).num_hours().max(1) as f64;
            out.push((v.title, v.url, v.visits as f64 / age.sqrt()));
        }
    }
    out.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    Ok(out.into_iter().take(8).map(|(t, u, _)| (t, u)).collect())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Login {
    id: String,
    origin: String,
    username: String,
    password: String,
    #[serde(default)]
    note: String,
    created: DateTime<Utc>,
    updated: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LoginInfo {
    pub id: String,
    pub origin: String,
    pub username: String,
    pub note: String,
    pub updated: DateTime<Utc>,
    pub strength: &'static str,
}

impl Drop for Login {
    fn drop(&mut self) {
        use extras::zeroize::Zeroize;
        self.password.zeroize();
    }
}

fn origin_of(raw: &str) -> Result<String> {
    let text = if raw.contains("://") { raw.trim().to_string() } else { format!("https://{}", raw.trim()) };
    let url = Url::parse(&text).with_context(|| format!("{raw} is not a site address"))?;
    ensure!(matches!(url.scheme(), "http" | "https") && url.host_str().is_some(), "{raw} is not a site address");
    Ok(url.origin().ascii_serialization())
}

pub use extras::password::generate_password;
use extras::password::strength;

fn logins(workspace: &Path) -> Result<Vec<Login>> {
    load(workspace, "logins")
}

fn info(l: &Login) -> LoginInfo {
    LoginInfo {
        id: l.id.clone(),
        origin: l.origin.clone(),
        username: l.username.clone(),
        note: l.note.clone(),
        updated: l.updated,
        strength: strength(&l.password),
    }
}

pub fn login_list(workspace: &Path) -> Result<Vec<LoginInfo>> {
    let mut list: Vec<LoginInfo> = logins(workspace)?.iter().map(info).collect();
    list.sort_by(|a, b| a.origin.cmp(&b.origin).then_with(|| a.username.cmp(&b.username)));
    Ok(list)
}

pub fn login_for(workspace: &Path, page: &str) -> Result<Vec<LoginInfo>> {
    let origin = origin_of(page)?;
    ensure!(origin.starts_with("https://"), "saved passwords are only offered on HTTPS pages");
    Ok(logins(workspace)?.iter().filter(|l| l.origin == origin).map(info).collect())
}

pub fn login_reveal(workspace: &Path, id: &str) -> Result<Zeroizing<String>> {
    let list = logins(workspace)?;
    let login = list.iter().find(|l| l.id == id).context("that login is no longer saved")?;
    Ok(Zeroizing::new(login.password.clone()))
}

pub fn login_fill(workspace: &Path, id: &str, page: &str) -> Result<(String, Zeroizing<String>)> {
    let origin = origin_of(page)?;
    ensure!(origin.starts_with("https://"), "saved passwords are only filled on HTTPS pages");
    let list = logins(workspace)?;
    let login = list.iter().find(|l| l.id == id).context("that login is no longer saved")?;
    ensure!(login.origin == origin, "this login belongs to {}, not {origin}", login.origin);
    Ok((login.username.clone(), Zeroizing::new(login.password.clone())))
}

pub fn login_save(
    workspace: &Path,
    id: Option<&str>,
    site: &str,
    username: &str,
    password: &str,
    note: &str,
) -> Result<Vec<LoginInfo>> {
    let origin = origin_of(site)?;
    ensure!(!password.is_empty() && password.len() <= 1024, "the password must be 1 to 1024 characters");
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = logins(workspace)?;
    let username = clean(username, 300);
    let target = match id {
        Some(id) => list.iter().position(|l| l.id == id),
        None => list.iter().position(|l| l.origin == origin && l.username == username),
    };
    match target {
        Some(at) => {
            let l = &mut list[at];
            l.origin = origin;
            l.username = username;
            l.password = password.to_string();
            l.note = clean(note, MAX_TEXT);
            l.updated = Utc::now();
        }
        None => {
            ensure!(list.len() < MAX_LOGINS, "Cascade keeps at most {MAX_LOGINS} logins");
            list.push(Login {
                id: new_id()?,
                origin,
                username,
                password: password.to_string(),
                note: clean(note, MAX_TEXT),
                created: Utc::now(),
                updated: Utc::now(),
            });
        }
    }
    save(workspace, "logins", &list)?;
    login_list(workspace)
}

pub fn login_remove(workspace: &Path, id: &str) -> Result<Vec<LoginInfo>> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = logins(workspace)?;
    list.retain(|l| l.id != id);
    save(workspace, "logins", &list)?;
    login_list(workspace)
}

fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

pub fn import_logins_csv(workspace: &Path, text: &str) -> Result<usize> {
    ensure!(text.len() <= 16 << 20, "the file is larger than 16 MB");
    let rows = csv_rows(text);
    let header: Vec<String> =
        rows.first().context("the file is empty")?.iter().map(|h| h.trim().to_ascii_lowercase()).collect();
    let col = |names: &[&str]| header.iter().position(|h| names.contains(&h.as_str()));
    let url = col(&["url", "origin", "website", "login_uri", "web site"])
        .context("the file has no url column; export passwords as CSV from the other browser")?;
    let user = col(&["username", "login", "login_username", "user name"]).context("the file has no username column")?;
    let pass = col(&["password", "login_password"]).context("the file has no password column")?;
    let note = col(&["note", "notes", "extra"]);
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = logins(workspace)?;
    let mut added = 0;
    for row in rows.iter().skip(1) {
        let (Some(site), Some(name), Some(secret)) = (row.get(url), row.get(user), row.get(pass)) else { continue };
        let Ok(origin) = origin_of(site) else { continue };
        if secret.is_empty() || secret.len() > 1024 || list.len() >= MAX_LOGINS {
            continue;
        }
        let name = clean(name, 300);
        if let Some(existing) = list.iter_mut().find(|l| l.origin == origin && l.username == name) {
            if existing.password != *secret {
                existing.password = secret.clone();
                existing.updated = Utc::now();
                added += 1;
            }
            continue;
        }
        let memo = note.and_then(|n| row.get(n)).map(|n| clean(n, MAX_TEXT)).unwrap_or_default();
        list.push(Login {
            id: new_id()?,
            origin,
            username: name,
            password: secret.clone(),
            note: memo,
            created: Utc::now(),
            updated: Utc::now(),
        });
        added += 1;
    }
    save(workspace, "logins", &list)?;
    Ok(added)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SiteStyle {
    pub css: String,
    pub html: String,
    pub script: String,
    pub enabled: bool,
}

fn host_key(raw: &str) -> Result<String> {
    let text = if raw.contains("://") { raw.to_string() } else { format!("https://{raw}") };
    let host = Url::parse(&text)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_ascii_lowercase()))
        .with_context(|| format!("{raw} is not a site"))?;
    Ok(host)
}

pub fn styles(workspace: &Path) -> Result<BTreeMap<String, SiteStyle>> {
    load(workspace, "styles")
}

pub fn style_for(workspace: &Path, page: &str) -> Result<Option<SiteStyle>> {
    let host = host_key(page)?;
    let all = styles(workspace)?;
    let mut found: Option<SiteStyle> = None;
    let mut labels = host.as_str();
    loop {
        if let Some(style) = all.get(labels).filter(|s| s.enabled) {
            found = Some(style.clone());
            break;
        }
        match labels.split_once('.') {
            Some((_, rest)) if rest.contains('.') => labels = rest,
            _ => break,
        }
    }
    Ok(found)
}

pub fn style_save(workspace: &Path, site: &str, style: SiteStyle) -> Result<BTreeMap<String, SiteStyle>> {
    let host = host_key(site)?;
    ensure!(
        style.css.len() + style.html.len() + style.script.len() <= MAX_STYLE,
        "a site style is at most {} KB",
        MAX_STYLE / 1024
    );
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = styles(workspace)?;
    if style.css.trim().is_empty() && style.html.trim().is_empty() && style.script.trim().is_empty() {
        all.remove(&host);
    } else {
        all.insert(host, style);
    }
    save(workspace, "styles", &all)?;
    Ok(all)
}

pub fn style_script(style: &SiteStyle) -> Option<String> {
    if !style.enabled {
        return None;
    }
    let css = serde_json::to_string(&style.css).ok()?;
    let html = serde_json::to_string(&style.html).ok()?;
    let mut out = format!(
        "(()=>{{const k='cascade-site-style';if(document.getElementById(k))return;const s=document.createElement('style');s.id=k;s.textContent={css};(document.head||document.documentElement).appendChild(s);const h={html};if(h){{const d=document.createElement('div');d.id=k+'-html';d.innerHTML=h;document.body&&document.body.appendChild(d);}}}})();"
    );
    if !style.script.trim().is_empty() {
        out.push_str(&format!("\ntry{{{}\n}}catch(e){{console.error('Cascade site script:',e)}}", style.script));
    }
    Some(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct Source {
    pub browser: String,
    pub path: PathBuf,
    pub kind: &'static str,
}

pub fn sources() -> Vec<Source> {
    let mut out = Vec::new();
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from);
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    let chromium = [
        ("Google Chrome", "Google/Chrome/User Data"),
        ("Microsoft Edge", "Microsoft/Edge/User Data"),
        ("Brave", "BraveSoftware/Brave-Browser/User Data"),
        ("Vivaldi", "Vivaldi/User Data"),
        ("Chromium", "Chromium/User Data"),
    ];
    let mut roots: Vec<(String, PathBuf)> = Vec::new();
    if let Some(local) = &local {
        roots.extend(chromium.iter().map(|(name, rel)| (name.to_string(), local.join(rel))));
    }
    if let Some(roaming) = &roaming {
        roots.push(("Opera".into(), roaming.join("Opera Software/Opera Stable")));
    }
    if let Some(home) = &home {
        roots.push(("Google Chrome".into(), home.join(".config/google-chrome")));
        roots.push(("Chromium".into(), home.join(".config/chromium")));
        roots.push(("Brave".into(), home.join(".config/BraveSoftware/Brave-Browser")));
        roots.push(("Google Chrome".into(), home.join("Library/Application Support/Google/Chrome")));
    }
    for (name, root) in roots {
        for profile in ["Default", "Profile 1", "Profile 2", "Profile 3", ""] {
            let file = if profile.is_empty() { root.join("Bookmarks") } else { root.join(profile).join("Bookmarks") };
            if file.is_file() {
                out.push(Source {
                    browser: if profile.is_empty() || profile == "Default" {
                        name.clone()
                    } else {
                        format!("{name} ({profile})")
                    },
                    path: file,
                    kind: "chromium",
                });
            }
        }
    }
    let firefox = [
        roaming.as_ref().map(|r| r.join("Mozilla/Firefox/Profiles")),
        home.as_ref().map(|h| h.join(".mozilla/firefox")),
        home.as_ref().map(|h| h.join("Library/Application Support/Firefox/Profiles")),
    ];
    for root in firefox.into_iter().flatten() {
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        for entry in entries.flatten() {
            let backups = entry.path().join("bookmarkbackups");
            let newest = std::fs::read_dir(&backups)
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().ends_with(".jsonlz4"))
                .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
            if let Some(file) = newest {
                out.push(Source {
                    browser: format!("Firefox ({})", entry.file_name().to_string_lossy()),
                    path: file.path(),
                    kind: "firefox",
                });
            }
        }
    }
    out
}

fn chromium_walk(node: &serde_json::Value, folder: &str, out: &mut Vec<(String, String, String)>) {
    match node["type"].as_str() {
        Some("url") => out.push((
            node["name"].as_str().unwrap_or_default().into(),
            node["url"].as_str().unwrap_or_default().into(),
            folder.into(),
        )),
        _ => {
            let name = node["name"].as_str().unwrap_or_default();
            let path = if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") };
            for child in node["children"].as_array().into_iter().flatten() {
                chromium_walk(child, &path, out);
            }
        }
    }
}

fn firefox_walk(node: &serde_json::Value, folder: &str, out: &mut Vec<(String, String, String)>) {
    if let Some(uri) = node["uri"].as_str() {
        out.push((node["title"].as_str().unwrap_or_default().into(), uri.into(), folder.into()));
        return;
    }
    let title = node["title"].as_str().unwrap_or_default();
    let path =
        if folder.is_empty() || title.is_empty() { format!("{folder}{title}") } else { format!("{folder}/{title}") };
    for child in node["children"].as_array().into_iter().flatten() {
        firefox_walk(child, &path, out);
    }
}

fn lz4_block(input: &[u8], size: usize) -> Result<Vec<u8>> {
    ensure!(size <= 64 << 20, "the bookmark backup is too large");
    let mut out = Vec::with_capacity(size);
    let mut i = 0;
    while i < input.len() {
        let token = input[i];
        i += 1;
        let mut literal = (token >> 4) as usize;
        if literal == 15 {
            loop {
                let b = *input.get(i).context("truncated backup")?;
                i += 1;
                literal += b as usize;
                if b != 255 {
                    break;
                }
            }
        }
        out.extend_from_slice(input.get(i..i + literal).context("truncated backup")?);
        i += literal;
        if i >= input.len() {
            break;
        }
        let offset = u16::from_le_bytes([input[i], *input.get(i + 1).context("truncated backup")?]) as usize;
        i += 2;
        ensure!(offset > 0 && offset <= out.len(), "the bookmark backup is damaged");
        let mut length = (token & 15) as usize;
        if length == 15 {
            loop {
                let b = *input.get(i).context("truncated backup")?;
                i += 1;
                length += b as usize;
                if b != 255 {
                    break;
                }
            }
        }
        length += 4;
        ensure!(out.len() + length <= size, "the bookmark backup is damaged");
        let start = out.len() - offset;
        for k in 0..length {
            out.push(out[start + k]);
        }
    }
    Ok(out)
}

fn netscape(html: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut folders: Vec<String> = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut at = 0;
    while let Some(open) = lower[at..].find('<').map(|o| at + o) {
        let Some(close) = lower[open..].find('>').map(|c| open + c) else { break };
        let tag = &lower[open + 1..close];
        if tag.starts_with("h3") {
            let end = lower[close..].find("</h3>").map(|e| close + e).unwrap_or(close + 1);
            folders.push(crate::documents::html_to_text(&html[close + 1..end], &mut Vec::new()));
        } else if tag.starts_with("/dl") {
            folders.pop();
        } else if tag.starts_with("a ") {
            let raw = &html[open + 1..close];
            let href = raw
                .to_ascii_lowercase()
                .find("href=\"")
                .and_then(|h| raw[h + 6..].split('"').next())
                .unwrap_or_default()
                .to_string();
            let end = lower[close..].find("</a>").map(|e| close + e).unwrap_or(close + 1);
            let title = crate::documents::html_to_text(&html[close + 1..end], &mut Vec::new());
            out.push((title, href.replace("&amp;", "&"), folders.join("/")));
        }
        at = close + 1;
    }
    out
}

pub fn import_bookmarks(workspace: &Path, path: &Path, browser: &str) -> Result<usize> {
    let bytes = crate::vault::read_bounded(path, 64 << 20)?;
    let mut found = Vec::new();
    let folder = format!("Imported from {}", clean(browser, 60));
    if bytes.starts_with(b"mozLz40\0") {
        ensure!(bytes.len() > 12, "the Firefox backup is empty");
        let size = u32::from_le_bytes(bytes[8..12].try_into()?) as usize;
        let json: serde_json::Value = serde_json::from_slice(&lz4_block(&bytes[12..], size)?)?;
        firefox_walk(&json, &folder, &mut found);
    } else if let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes) {
        if json["roots"].is_object() {
            for root in ["bookmark_bar", "other", "synced"] {
                chromium_walk(&json["roots"][root], &folder, &mut found);
            }
        } else {
            firefox_walk(&json, &folder, &mut found);
        }
    } else {
        let text = String::from_utf8_lossy(&bytes);
        ensure!(
            text.to_ascii_lowercase().contains("<!doctype netscape-bookmark-file"),
            "this is not a bookmark file Cascade can read; export bookmarks as HTML from the other browser"
        );
        found = netscape(&text)
            .into_iter()
            .map(|(t, u, f)| (t, u, if f.is_empty() { folder.clone() } else { format!("{folder}/{f}") }))
            .collect();
    }
    if found.is_empty() {
        bail!("no bookmarks were found in that file");
    }
    merge_bookmarks(workspace, found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_csv_with_quotes() {
        let rows = csv_rows("name,url,username,password\n\"a, b\",https://x.test,me,\"p\"\"w\"\n");
        assert_eq!(rows[1], vec!["a, b", "https://x.test", "me", "p\"w"]);
    }

    #[test]
    fn decodes_lz4_blocks() {
        let data = [0x51, b'a', b'b', b'c', b'd', b'e', 5, 0, 0x50, b'x', b'y', b'z', b'w', b'v'];
        assert_eq!(lz4_block(&data, 15).unwrap(), b"abcdeabcdexyzwv".to_vec());
    }

    #[test]
    fn parses_netscape_bookmarks() {
        let html = "<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><DT><H3>Work</H3><DL><DT><A HREF=\"https://a.test/?x=1&amp;y=2\">A &amp; B</A></DL><DT><A HREF=\"https://b.test\">B</A></DL>";
        let found = netscape(html);
        assert_eq!(found[0], ("A & B".into(), "https://a.test/?x=1&y=2".into(), "Work".into()));
        assert_eq!(found[1].2, "");
    }
}

/// A suggestion of the self-learning address bar: a page (bookmark, visited before, or in the local
/// web index) or something Cascade remembers about the topic.
#[derive(Debug, Clone, Serialize)]
pub struct Suggestion {
    pub title: String,
    pub url: Option<String>,
    /// "bookmark", "history", "indexed" or "memory".
    pub kind: &'static str,
    pub detail: String,
}

/// Address bar suggestions ranked by the memory network: pages on the same topic come up even when
/// the typed words are not in their title, and what the user picked before ranks higher next time.
pub fn suggest_learned(workspace: &Path, typed: &str) -> Result<Vec<Suggestion>> {
    let needle = typed.trim().to_lowercase();
    if needle.chars().count() < 2 {
        return Ok(Vec::new());
    }
    if !crate::features::enabled(workspace, "memory.neural") {
        return Ok(suggest(workspace, typed)?
            .into_iter()
            .map(|(title, url)| Suggestion { title, url: Some(url), kind: "history", detail: String::new() })
            .collect());
    }
    let marks = bookmarks(workspace)?;
    let visits: Vec<Visit> = load(workspace, "history")?;
    let indexed = if crate::features::enabled(workspace, "tool.web_index") {
        crate::crawl::search(workspace, typed, 6).unwrap_or_default()
    } else {
        Vec::new()
    };
    let now = Utc::now();
    let mut pages: Vec<(f32, Suggestion)> = crate::memory::neural::with(workspace, |net| {
        let mut out: Vec<(f32, Suggestion)> = Vec::new();
        let mut push = |title: &str, url: &str, kind: &'static str, keyword: f32, age_days: f32, detail: String| {
            if out.iter().any(|(_, s)| s.url.as_deref() == Some(url)) {
                return;
            }
            let text = format!("{title} {}", url.replace(['/', '.', '-', '_'], " "));
            let score = net.score(typed, &text, url, crate::memory::neural::Signals { keyword, age_days, link: 0.0 });
            let literal = url.to_lowercase().contains(&needle) || title.to_lowercase().contains(&needle);
            if literal || score >= 0.45 {
                out.push((
                    score + if literal { 0.5 } else { 0.0 } + if kind == "bookmark" { 0.2 } else { 0.0 },
                    Suggestion { title: title.to_string(), url: Some(url.to_string()), kind, detail },
                ));
            }
        };
        for b in &marks {
            push(&b.title, &b.url, "bookmark", 1.0, 0.0, String::new());
        }
        for v in &visits {
            push(
                &v.title,
                &v.url,
                "history",
                (v.visits as f32).ln_1p(),
                (now - v.last).num_hours().max(0) as f32 / 24.0,
                String::new(),
            );
        }
        for hit in &indexed {
            push(
                &hit.title,
                &hit.url,
                "indexed",
                hit.score,
                ((now.timestamp() - hit.fetched).max(0) as f32) / 86_400.0,
                hit.snippet.chars().take(140).collect(),
            );
        }
        out
    });
    pages.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut list: Vec<Suggestion> = pages.into_iter().take(7).map(|(_, s)| s).collect();
    if needle.chars().count() >= 4 {
        for memory in crate::memory::recall(workspace, typed, None).unwrap_or_default().into_iter().take(2) {
            list.push(Suggestion {
                title: memory.title.clone(),
                url: None,
                kind: "memory",
                detail: memory.text.chars().take(240).collect(),
            });
        }
    }
    Ok(list)
}

/// Learns from the address bar: the picked suggestion helped with what was typed, the ones shown
/// above it did not. The network also follows what the user reads.
pub fn learn_pick(workspace: &Path, typed: &str, picked: &(String, String), skipped: &[(String, String)]) {
    if !crate::features::enabled(workspace, "memory.neural") {
        return;
    }
    crate::memory::neural::with(workspace, |net| {
        let signals = crate::memory::neural::Signals::default();
        let text = |(title, url): &(String, String)| format!("{title} {}", url.replace(['/', '.', '-', '_'], " "));
        net.learn(typed, &text(picked), &picked.1, signals, 1.0);
        for other in skipped.iter().take(3) {
            net.learn(typed, &text(other), &other.1, signals, 0.0);
        }
        net.observe(&picked.0);
    });
}

/// Follows what the user reads, so pages and memories on those topics rank higher.
pub fn observe_page(workspace: &Path, title: &str) {
    if crate::features::enabled(workspace, "memory.neural") && !title.trim().is_empty() {
        crate::memory::neural::with(workspace, |net| net.observe(title));
    }
}
