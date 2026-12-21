//! The Cascade browser's safety layer: every address the browser or a tool opens is checked here before it loads.
//! It upgrades plain HTTP, refuses private and reserved addresses, applies the network policy, and blocks ads,
//! trackers and dangerous sites with SE's filter lists. [`proxy`] is the local HTTP proxy that puts the same rules
//! in front of the browser's web view and of commands the assistant runs.

pub mod features;
pub mod proxy;
pub mod shield;

use anyhow::{Context, Result, bail, ensure};
use extras::sha2::{Digest, Sha256};
use se::filters::{self, Resource};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use url::{Host, Url};

pub const MAX_COSMETIC_RULES: usize = 6000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Initiator {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Decision {
    Allow,
    Upgrade { url: String },
    Block { reason: String },
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    pub local_pages: bool,
    pub blocker: bool,
}

impl Options {
    pub fn for_workspace(workspace: &Path) -> Self {
        Self { local_pages: false, blocker: features::enabled(workspace, "browser.blocker") }
    }
}

fn block(reason: impl Into<String>) -> Decision {
    Decision::Block { reason: reason.into() }
}

fn local_host(host: &Host<&str>) -> bool {
    match host {
        Host::Domain(d) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            d == "localhost" || d.ends_with(".localhost")
        }
        Host::Ipv4(ip) => ip.is_loopback(),
        Host::Ipv6(ip) => ip.is_loopback(),
    }
}

fn private_name(domain: &str) -> bool {
    let d = domain.trim_end_matches('.').to_ascii_lowercase();
    !d.contains('.')
        || [".local", ".lan", ".home", ".internal", ".intranet", ".corp", ".home.arpa"].iter().any(|s| d.ends_with(s))
        || d == "metadata.google.internal"
}

pub fn decide(
    workspace: &Path,
    raw: &str,
    source: Option<&str>,
    kind: Resource,
    initiator: Initiator,
    context: Options,
) -> Decision {
    let Ok(mut url) = Url::parse(raw.trim()) else { return block("not a valid address") };
    let top = matches!(kind, Resource::Document);
    match url.scheme() {
        "about" | "blob" => return Decision::Allow,
        "data" if !top => return Decision::Allow,
        "data" => return block("data: pages cannot be opened directly"),
        "http" | "https" | "ws" | "wss" => {}
        other => return block(format!("{other}: addresses are not opened by the browser")),
    }
    if !url.username().is_empty() || url.password().is_some() {
        return block("addresses with embedded credentials are blocked");
    }
    let Some(host) = url.host().map(|h| h.to_owned()) else { return block("the address has no host") };
    let host_ref = match &host {
        Host::Domain(d) => Host::Domain(d.as_str()),
        Host::Ipv4(ip) => Host::Ipv4(*ip),
        Host::Ipv6(ip) => Host::Ipv6(*ip),
    };
    let local = local_host(&host_ref);
    if local {
        if !context.local_pages {
            return block("local pages open only from a chat or when you allow local pages");
        }
        return Decision::Allow;
    }
    match &host {
        Host::Ipv4(ip) if !netwrd::is_global(IpAddr::V4(*ip)) => {
            return block(format!("{ip} is a private or reserved address"));
        }
        Host::Ipv6(ip) if !netwrd::is_global(IpAddr::V6(*ip)) => {
            return block(format!("{ip} is a private or reserved address"));
        }
        Host::Domain(d) if private_name(d) => return block(format!("{d} is a local network name")),
        _ => {}
    }
    if initiator == Initiator::Assistant {
        if !features::enabled(workspace, "browser.ai") {
            return block("the assistant cannot use the browser while AI in the browser is off");
        }
        let policy = netwrd::load(workspace).unwrap_or_default();
        let mut secure = url.clone();
        if secure.scheme() == "http" {
            let _ = secure.set_scheme("https");
        }
        if !netwrd::allowed(&policy, &secure) {
            return block("the network policy does not allow the assistant to open this site");
        }
    }
    let host_name = host.to_string().trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    let settings = se::settings(workspace);
    if top && settings.blocked_sites.iter().any(|site| filters::host_suffixes(&host_name).any(|s| s == site)) {
        return block(format!("you blocked {host_name}"));
    }
    if context.blocker {
        let engine = se::lists::engine(workspace);
        let source_host =
            source.and_then(|s| Url::parse(s).ok()).and_then(|u| u.host_str().map(str::to_ascii_lowercase));
        let verdict = engine.check(&filters::Request {
            url: url.as_str(),
            host: &host_name,
            source_host: source_host.as_deref(),
            kind,
        });
        if verdict.blocked {
            let category = verdict.category.map(|c| c.label()).unwrap_or("blocked");
            let dangerous = matches!(verdict.category, Some(filters::Category::Malware | filters::Category::Phishing));
            if !top || dangerous {
                return block(format!("{category} ({host_name})"));
            }
        }
    }
    match url.scheme() {
        "http" => {
            let _ = url.set_scheme("https");
            Decision::Upgrade { url: url.to_string() }
        }
        "ws" => {
            let _ = url.set_scheme("wss");
            Decision::Upgrade { url: url.to_string() }
        }
        _ => Decision::Allow,
    }
}

pub fn cosmetic_css(workspace: &Path, page: &str) -> String {
    if !features::enabled(workspace, "browser.blocker") {
        return String::new();
    }
    let Some(host) = Url::parse(page).ok().and_then(|u| u.host_str().map(str::to_ascii_lowercase)) else {
        return String::new();
    };
    let engine = se::lists::engine(workspace);
    let mut css = String::new();
    for selector in engine.cosmetic_for(&host).iter().take(MAX_COSMETIC_RULES) {
        if selector.len() > 512 || selector.contains(['\\', '@', ';']) || selector.contains("/*") {
            continue;
        }
        css.push_str(selector);
        css.push_str("{display:none!important}\n");
    }
    css
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Safe,
    Caution,
    Dangerous,
}

#[derive(Debug, Clone, Serialize)]
pub struct Sniffed {
    pub kind: &'static str,
    pub extension: &'static str,
    pub executable: bool,
}

const SIGNATURES: &[(&[u8], &str, &str, bool)] = &[
    (b"MZ", "Windows program", "exe", true),
    (b"\x7fELF", "Linux program", "elf", true),
    (b"\xcf\xfa\xed\xfe", "macOS program", "macho", true),
    (b"\xca\xfe\xba\xbe", "macOS program", "macho", true),
    (b"#!", "script", "sh", true),
    (b"%PDF-", "PDF document", "pdf", false),
    (b"\x89PNG\r\n\x1a\n", "PNG image", "png", false),
    (b"\xff\xd8\xff", "JPEG image", "jpg", false),
    (b"GIF87a", "GIF image", "gif", false),
    (b"GIF89a", "GIF image", "gif", false),
    (b"PK\x03\x04", "ZIP archive", "zip", false),
    (b"Rar!\x1a\x07", "RAR archive", "rar", false),
    (b"7z\xbc\xaf\x27\x1c", "7-Zip archive", "7z", false),
    (b"\x1f\x8b", "gzip archive", "gz", false),
    (b"ID3", "MP3 audio", "mp3", false),
    (b"fLaC", "FLAC audio", "flac", false),
    (b"OggS", "Ogg media", "ogg", false),
    (b"\x1a\x45\xdf\xa3", "WebM or MKV video", "webm", false),
    (b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1", "Office or MSI file", "msi", true),
    (b"GGUF", "GGUF model", "gguf", false),
];

pub fn sniff(head: &[u8]) -> Option<Sniffed> {
    if head.len() >= 12 && &head[0..4] == b"RIFF" {
        let kind = match &head[8..12] {
            b"WEBP" => ("WebP image", "webp"),
            b"WAVE" => ("WAV audio", "wav"),
            b"AVI " => ("AVI video", "avi"),
            _ => ("RIFF file", "riff"),
        };
        return Some(Sniffed { kind: kind.0, extension: kind.1, executable: false });
    }
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        return Some(Sniffed { kind: "MP4 media", extension: "mp4", executable: false });
    }
    SIGNATURES.iter().find(|(magic, ..)| head.starts_with(magic)).map(|(_, kind, extension, executable)| Sniffed {
        kind,
        extension,
        executable: *executable,
    })
}

const RISKY_EXTENSIONS: &[&str] = &[
    "exe",
    "msi",
    "msix",
    "appx",
    "bat",
    "cmd",
    "com",
    "scr",
    "pif",
    "cpl",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "lnk",
    "url",
    "reg",
    "dll",
    "sys",
    "jar",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "application",
    "appref-ms",
    "chm",
    "inf",
    "sh",
    "app",
    "dmg",
    "pkg",
    "deb",
    "rpm",
    "apk",
    "xll",
    "docm",
    "xlsm",
    "pptm",
    "one",
    "library-ms",
    "search-ms",
    "settingcontent-ms",
];

fn extension_of(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

pub fn safe_file_name(suggested: &str) -> String {
    let base = suggested.rsplit(['/', '\\']).next().unwrap_or("");
    let mut name: String = base
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\u{202e}' | '\u{202d}' | '\u{200e}' | '\u{200f}'
                )
        })
        .collect();
    name = name.trim().trim_end_matches(['.', ' ']).to_string();
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if name.is_empty() || name.starts_with('.') || reserved {
        name = format!("download{}", if name.is_empty() { String::new() } else { format!("-{name}") });
    }
    if name.chars().count() > 150 {
        let extension = extension_of(&name);
        let stem: String = name.chars().take(140).collect();
        name = if extension.is_empty() || extension.len() > 8 { stem } else { format!("{stem}.{extension}") };
    }
    name
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub path: PathBuf,
    pub name: String,
    pub risk: Risk,
    pub warnings: Vec<String>,
    pub sniffed: Option<Sniffed>,
    pub needs_confirmation: bool,
}

pub fn plan_download(directory: &Path, suggested: &str, head: &[u8], content_type: Option<&str>) -> Plan {
    let mut name = safe_file_name(suggested);
    let extension = extension_of(&name);
    let sniffed = sniff(head);
    let mut warnings = Vec::new();
    let mut risk = Risk::Safe;
    if name.matches('.').count() >= 2 && RISKY_EXTENSIONS.contains(&extension.as_str()) {
        warnings.push(format!("{name} hides a program behind a second extension"));
        risk = Risk::Dangerous;
    }
    if RISKY_EXTENSIONS.contains(&extension.as_str()) {
        warnings.push(format!(".{extension} files can run code on this computer"));
        risk = risk.max_with(Risk::Dangerous);
    }
    if let Some(found) = &sniffed {
        let same = found.extension == extension
            || matches!(
                (found.extension, extension.as_str()),
                ("jpg", "jpeg")
                    | (
                        "zip",
                        "docx" | "xlsx" | "pptx" | "odt" | "ods" | "epub" | "jar" | "apk" | "whl" | "nupkg" | "vsix"
                    )
                    | ("mp4", "m4a" | "mov" | "m4v" | "3gp")
                    | ("msi", "doc" | "xls" | "ppt")
                    | ("exe", "dll" | "scr" | "sys" | "com")
                    | ("gz", "tgz")
                    | ("ogg", "oga" | "ogv" | "opus")
                    | ("webm", "mkv")
                    | ("sh", "py" | "pl" | "rb")
            );
        if !same && !extension.is_empty() {
            warnings.push(format!("the file says .{extension} but its content is a {}", found.kind));
            risk = risk.max_with(if found.executable { Risk::Dangerous } else { Risk::Caution });
        }
        if found.executable {
            risk = risk.max_with(Risk::Dangerous);
            if !RISKY_EXTENSIONS.contains(&extension.as_str()) && extension != found.extension {
                name = format!("{name}.{}", found.extension);
            }
        }
    }
    if let Some(declared) = content_type.map(|c| c.split(';').next().unwrap_or("").trim().to_ascii_lowercase()) {
        let program = matches!(
            declared.as_str(),
            "application/x-msdownload"
                | "application/x-msdos-program"
                | "application/x-dosexec"
                | "application/vnd.microsoft.portable-executable"
                | "application/x-sh"
                | "application/x-msi"
                | "application/hta"
                | "application/java-archive"
        );
        if program {
            warnings.push(format!("the site sent it as {declared}"));
            risk = risk.max_with(Risk::Dangerous);
        }
    }
    warnings.dedup();
    let path = unique_path(directory, &name);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name);
    Plan { path, name, risk, needs_confirmation: risk == Risk::Dangerous, warnings, sniffed }
}

trait MaxWith {
    fn max_with(self, other: Self) -> Self;
}

impl MaxWith for Risk {
    fn max_with(self, other: Self) -> Self {
        let rank = |r: Risk| match r {
            Risk::Safe => 0,
            Risk::Caution => 1,
            Risk::Dangerous => 2,
        };
        if rank(other) > rank(self) { other } else { self }
    }
}

fn unique_path(directory: &Path, name: &str) -> PathBuf {
    let first = directory.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (1..10_000)
        .map(|n| directory.join(format!("{stem} ({n}){extension}")))
        .find(|p| !p.exists())
        .unwrap_or_else(|| directory.join(format!("{stem}-{}{extension}", chrono::Utc::now().timestamp_millis())))
}

#[derive(Debug, Clone, Serialize)]
pub struct Saved {
    pub path: PathBuf,
    pub bytes: u64,
    pub sha256: String,
}

pub struct Download {
    part: PathBuf,
    target: PathBuf,
    file: std::fs::File,
    hasher: Sha256,
    bytes: u64,
    limit: u64,
}

impl Download {
    pub fn start(plan: &Plan, confirmed: bool, limit: u64) -> Result<Self> {
        ensure!(!plan.needs_confirmation || confirmed, "this download can run code; confirm it first");
        let directory = plan.path.parent().context("the download has no folder")?;
        std::fs::create_dir_all(directory)?;
        let part = plan.path.with_file_name(format!("{}.part", plan.name));
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)
            .with_context(|| format!("cannot create {}", part.display()))?;
        Ok(Self { part, target: plan.path.clone(), file, hasher: Sha256::new(), bytes: 0, limit })
    }

    pub fn write(&mut self, chunk: &[u8]) -> Result<()> {
        self.bytes += chunk.len() as u64;
        if self.bytes > self.limit {
            bail!("the download is larger than the {} byte limit", self.limit);
        }
        self.hasher.update(chunk);
        self.file.write_all(chunk)?;
        Ok(())
    }

    pub fn finish(mut self, source: Option<&str>) -> Result<Saved> {
        self.file.flush()?;
        self.file.sync_all()?;
        let target = if self.target.exists() {
            unique_path(
                self.target.parent().unwrap_or(Path::new(".")),
                &self.target.file_name().unwrap_or_default().to_string_lossy(),
            )
        } else {
            self.target.clone()
        };
        std::fs::rename(&self.part, &target)?;
        mark_of_the_web(&target, source);
        let sha256 = self.hasher.clone().finalize().iter().map(|b| format!("{b:02x}")).collect();
        let saved = Saved { path: target, bytes: self.bytes, sha256 };
        self.part = PathBuf::new();
        Ok(saved)
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        if !self.part.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.part);
        }
    }
}

pub fn mark_downloaded(path: &Path, source: Option<&str>) {
    mark_of_the_web(path, source);
}

#[cfg(windows)]
fn mark_of_the_web(path: &Path, source: Option<&str>) {
    let host = source
        .and_then(|s| Url::parse(s).ok())
        .filter(|u| u.scheme() == "https")
        .map(|u| format!("{}://{}/", u.scheme(), u.host_str().unwrap_or("")));
    let mut body = String::from("[ZoneTransfer]\r\nZoneId=3\r\n");
    if let Some(host) = host {
        body.push_str(&format!("HostUrl={host}\r\n"));
    }
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let _ = std::fs::write(PathBuf::from(stream), body);
}

#[cfg(not(windows))]
fn mark_of_the_web(_path: &Path, _source: Option<&str>) {}

pub fn devtools_allowed(workspace: &Path) -> bool {
    features::enabled(workspace, "browser.devtools")
}

pub fn ai_allowed(workspace: &Path) -> bool {
    features::enabled(workspace, "browser.ai")
}
