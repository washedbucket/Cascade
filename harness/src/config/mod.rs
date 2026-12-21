//! Cascade's settings (`.cascade/config.toml`): model, effort and thinking, permission mode, network mode, sampling for
//! the local engine, persona, theme and profile fields, loaded and saved with bounds on every field.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Files and folders shared with the other crates of the repository.
pub use extras::fs::{
    FileMemo, ROLLBACKS, canonical_workspace, previous_path, read_kept, root, write_atomic, write_kept,
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Effort {
    Fast,
    Low,
    Medium,
    High,
    Max,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Thinking {
    Auto,
    On,
    Off,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum PermissionMode {
    Manual,
    AutoAcceptEdits,
    Plan,
    Bypass,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum NetworkMode {
    Deny,
    Allow,
    Allowlist,
    Blocklist,
}

impl From<crate::network::Mode> for NetworkMode {
    fn from(mode: crate::network::Mode) -> Self {
        match mode {
            crate::network::Mode::Deny => Self::Deny,
            crate::network::Mode::Allow => Self::Allow,
            crate::network::Mode::Allowlist => Self::Allowlist,
            crate::network::Mode::Blocklist => Self::Blocklist,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CascadeConfig {
    pub effort: Effort,
    pub thinking: Thinking,
    pub permissions: PermissionMode,
    pub network: NetworkMode,
    pub autocompact: bool,
    pub compact_threshold: f32,
    pub context_window: usize,
    pub model: Option<String>,
    pub statusline: bool,
    pub mode: String,
    pub mode_instructions: BTreeMap<String, String>,
    pub plugin_grants: BTreeMap<String, Vec<String>>,
    pub persona: String,
    pub temperature: f32,
    pub top_p: f32,
    /// Local engine only: sample from the k most likely tokens (0 keeps all).
    pub top_k: usize,
    /// Local engine only: drop tokens below this share of the most likely one.
    pub min_p: f32,
    /// Local engine only: divides the logits of recently used tokens (1 turns it off).
    pub repeat_penalty: f32,
    /// Local engine only: subtracted from the logits of recently used tokens.
    pub presence_penalty: f32,
    pub max_tokens: usize,
    pub streaming: bool,
    pub safety: bool,
    pub auto_title: bool,
    pub show_thinking: bool,
    /// Keep earlier answers' reasoning in the prompt of local models (Preserve Thinking).
    pub preserve_thinking: bool,
    pub profile: Profile,
    pub close_to_tray: bool,
    pub keep_awake: bool,
    pub theme: Theme,
    pub language: String,
    pub fallback: Vec<String>,
    pub fallback_policy: crate::model::capability::FallbackPolicy,
    pub prefer_local: bool,
    pub uncensored_models: Vec<String>,
    pub subagent_cloud: bool,
    pub engine: crate::engine::resources::Resources,
    pub spaces: BTreeMap<String, crate::spaces::Setting>,
    /// The Auto model's router: which model decides and which models it picks from.
    pub router: crate::model::router::RouterConfig,
    /// Response styles the user wrote (name to instructions), next to the built-in ones.
    pub styles: BTreeMap<String, String>,
    /// Formatter per file extension (`rs` to `rustfmt`), one of the built-in formatters in `tools::format`.
    pub formatters: BTreeMap<String, String>,
    /// Terminal keys per action, such as `quit = "ctrl-q"` (`crate::keybinds`).
    pub keybinds: BTreeMap<String, String>,
    /// Language servers report errors after each change (`crate::lsp`).
    pub lsp: bool,
    /// The response style used when a message names none.
    pub style: String,
    /// How strongly the assistant's commands are sandboxed (High: the operating system; Low: software checks).
    pub sandbox: crate::security::level::Level,
}

pub const MAX_PERSONA_BYTES: usize = 16 * 1024;
pub const MAX_THEME_CSS: usize = 256 * 1024;
/// Cascade has two themes, black and white. Presets of older versions map to the one with the same tone.
pub const THEME_PRESETS: [&str; 2] = ["dark", "light"];
pub const BACKDROPS: [&str; 4] = ["none", "mica", "acrylic", "tabbed"];
pub const RENDERERS: [&str; 2] = ["browser", "native"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Theme {
    pub preset: String,
    /// One of the Studio look's palettes, empty for the standard colors.
    pub palette: String,
    pub accent: String,
    pub scale: f32,
    pub css: String,
    pub backdrop: String,
    pub tint: f32,
    /// How the desktop window is drawn: `browser` (the web view) or `native` (Nrl, no web view).
    pub render: String,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            preset: "dark".into(),
            palette: String::new(),
            accent: String::new(),
            scale: 1.0,
            css: String::new(),
            backdrop: "none".into(),
            tint: 0.42,
            render: "browser".into(),
        }
    }
}

fn mod_preset(preset: &str) -> bool {
    let Some(rest) = preset.strip_prefix("mod:") else { return false };
    let Some((module, name)) = rest.split_once('/') else { return false };
    [module, name].iter().all(|part| {
        !part.is_empty()
            && part.len() <= 64
            && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    })
}

impl Theme {
    pub fn tidy(&mut self) -> Result<()> {
        anyhow::ensure!(self.css.len() <= MAX_THEME_CSS, "the theme CSS is larger than {} KB", MAX_THEME_CSS / 1024);
        if !THEME_PRESETS.contains(&self.preset.as_str()) && !mod_preset(&self.preset) {
            self.preset =
                if matches!(self.preset.as_str(), "cascade" | "paper" | "contrast") { "light" } else { "dark" }.into();
            self.palette.clear();
            self.accent.clear();
        }
        if self.palette.len() > 32 || !self.palette.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
            self.palette.clear();
        }
        if !BACKDROPS.contains(&self.backdrop.as_str()) {
            self.backdrop = "none".into();
        }
        if !RENDERERS.contains(&self.render.as_str()) {
            self.render = "browser".into();
        }
        let hex = self.accent.len() == 7
            && self.accent.starts_with('#')
            && self.accent[1..].bytes().all(|b| b.is_ascii_hexdigit());
        if !hex {
            self.accent.clear();
        }
        self.scale = if self.scale.is_finite() { self.scale.clamp(0.85, 1.3) } else { 1.0 };
        self.tint = if self.tint.is_finite() { self.tint.clamp(0.05, 0.95) } else { 0.42 };
        Ok(())
    }
}
pub const MAX_PROFILE_FIELD: usize = 200;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Profile {
    pub full_name: String,
    pub call_me: String,
    pub work: String,
    pub preferences: String,
    pub avatar: String,
    pub onboarded: bool,
}

pub const MAX_AVATAR_BYTES: usize = 384 * 1024;

impl Profile {
    pub fn tidy(&mut self) -> Result<()> {
        if self.avatar.is_empty() {
            return Ok(());
        }
        anyhow::ensure!(
            self.avatar.len() <= MAX_AVATAR_BYTES,
            "the profile picture is larger than {} KB",
            MAX_AVATAR_BYTES / 1024
        );
        let image = ["data:image/png;base64,", "data:image/jpeg;base64,", "data:image/webp;base64,"]
            .iter()
            .find(|p| self.avatar.starts_with(*p));
        let Some(prefix) = image else { anyhow::bail!("the profile picture must be a PNG, JPEG or WebP image") };
        anyhow::ensure!(
            self.avatar[prefix.len()..]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'='),
            "the profile picture is not valid base64"
        );
        Ok(())
    }
}

impl Profile {
    pub fn prompt(&self) -> Option<String> {
        let clean = |s: &str, limit: usize| {
            s.chars().filter(|c| !c.is_control() || *c == '\n').take(limit).collect::<String>().trim().to_string()
        };
        let mut lines = Vec::new();
        let name = clean(&self.full_name, MAX_PROFILE_FIELD);
        let call = clean(&self.call_me, MAX_PROFILE_FIELD);
        if !name.is_empty() {
            lines.push(format!("The user's name is {name}."));
        }
        if !call.is_empty() {
            lines.push(format!("Address the user as {call}."));
        }
        let work = clean(&self.work, MAX_PROFILE_FIELD);
        if !work.is_empty() {
            lines.push(format!("Their work: {work}."));
        }
        let preferences = clean(&self.preferences, MAX_PERSONA_BYTES);
        if !preferences.is_empty() {
            lines.push(format!("Their preferences for your answers:\n{preferences}"));
        }
        (!lines.is_empty()).then(|| format!("<user_profile>\n{}\nUse this to fit your answers to the user; do not repeat it back or mention that you have it unless it matters.\n</user_profile>", lines.join("\n")))
    }
}
pub const LANGUAGES: [&str; 6] = ["Auto", "English", "Türkçe", "Deutsch", "Español", "Français"];

impl Default for CascadeConfig {
    fn default() -> Self {
        Self {
            effort: Effort::Medium,
            thinking: Thinking::Auto,
            permissions: PermissionMode::Manual,
            network: NetworkMode::Deny,
            autocompact: true,
            compact_threshold: 0.80,
            context_window: 32768,
            model: None,
            statusline: true,
            mode: "chat".into(),
            mode_instructions: BTreeMap::new(),
            plugin_grants: BTreeMap::new(),
            persona: String::new(),
            temperature: 0.7,
            top_p: 0.9,
            top_k: 40,
            min_p: 0.0,
            repeat_penalty: 1.1,
            presence_penalty: 0.0,
            max_tokens: 4096,
            streaming: true,
            safety: true,
            auto_title: true,
            show_thinking: true,
            preserve_thinking: false,
            profile: Profile::default(),
            close_to_tray: true,
            keep_awake: false,
            theme: Theme::default(),
            language: "Auto".into(),
            fallback: Vec::new(),
            fallback_policy: crate::model::capability::FallbackPolicy::Ask,
            prefer_local: true,
            uncensored_models: Vec::new(),
            subagent_cloud: false,
            engine: Default::default(),
            spaces: BTreeMap::new(),
            router: Default::default(),
            styles: BTreeMap::new(),
            formatters: BTreeMap::new(),
            keybinds: BTreeMap::new(),
            lsp: true,
            style: "normal".into(),
            sandbox: Default::default(),
        }
    }
}

pub fn config_path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("config.toml")
}

pub fn load(workspace: &Path) -> Result<CascadeConfig> {
    let p = config_path(workspace);
    if !p.exists() {
        return Ok(CascadeConfig::default());
    }
    let mut value: CascadeConfig = read_kept(&p, |path| Ok(extras::toml::from_str(&fs::read_to_string(path)?)?))?;
    value.compact_threshold = value.compact_threshold.clamp(0.50, 0.95);
    value.context_window = value.context_window.clamp(1024, 8_388_608);
    value.engine = value.engine.clamped();
    crate::engine::resources::apply(value.engine);
    // Bypass counts only with the sealed confirmation written when the user turned it on; a settings file changed by
    // anything else (a restored backup, another program) falls back to asking before each action.
    if value.permissions == PermissionMode::Bypass && !bypass_confirmed(workspace) {
        value.permissions = PermissionMode::Manual;
    }
    Ok(value)
}

const BYPASS_PURPOSE: &str = "bypass-confirmation";
const BYPASS_TEXT: &[u8] = b"the user confirmed bypass permissions for this workspace";

fn bypass_path(workspace: &Path) -> std::path::PathBuf {
    workspace.join(".cascade").join("bypass.sealed")
}

fn workspace_id(workspace: &Path) -> String {
    canonical_workspace(workspace).unwrap_or_else(|_| workspace.to_path_buf()).to_string_lossy().into_owned()
}

/// Whether bypass was confirmed here: the file must open with this workspace's vault key, under this workspace's
/// path, so it can neither be forged without the key nor copied from another workspace.
fn bypass_confirmed(workspace: &Path) -> bool {
    let Ok(sealed) = fs::read(bypass_path(workspace)) else { return false };
    let Ok(key) = crate::vault::master_key(workspace) else { return false };
    crate::vault::open(&key, BYPASS_PURPOSE, &workspace_id(workspace), &sealed)
        .is_ok_and(|text| text.as_slice() == BYPASS_TEXT)
}

fn record_bypass(workspace: &Path, on: bool) -> Result<()> {
    if !on {
        let _ = fs::remove_file(bypass_path(workspace));
        return Ok(());
    }
    let key = crate::vault::master_key(workspace)?;
    let sealed = crate::vault::seal(&key, BYPASS_PURPOSE, &workspace_id(workspace), BYPASS_TEXT)?;
    write_atomic(&bypass_path(workspace), &sealed)
}

pub fn save(workspace: &Path, value: &CascadeConfig) -> Result<()> {
    crate::engine::resources::apply(value.engine);
    write_kept(&config_path(workspace), extras::toml::to_string_pretty(value)?.as_bytes())
}

/// `cascade permissions [value]`: shows or sets the permission mode. Bypass needs the confirmation in the settings
/// screen, so it cannot be set here.
pub fn permissions(workspace: &Path, value: Option<&str>) -> Result<()> {
    let mut cfg = load(workspace)?;
    if let Some(value) = value {
        cfg.permissions = match value {
            "manual" => PermissionMode::Manual,
            "auto-accept-edits" => PermissionMode::AutoAcceptEdits,
            "plan" => PermissionMode::Plan,
            _ => anyhow::bail!("use manual, auto-accept-edits or plan; bypass is confirmed in the TUI settings"),
        };
        cfg = apply_update(workspace, cfg, false)?;
    }
    println!("{:?}", cfg.permissions);
    Ok(())
}

/// Saves the theme, `dark` or `light`.
pub fn set_theme(workspace: &Path, preset: &str) -> Result<()> {
    anyhow::ensure!(THEME_PRESETS.contains(&preset), "use dark or light");
    let mut cfg = load(workspace)?;
    cfg.theme.preset = preset.into();
    apply_update(workspace, cfg, false)?;
    Ok(())
}

/// `cascade theme [dark|light]`: shows or sets the theme.
pub fn theme(workspace: &Path, preset: Option<&str>) -> Result<()> {
    if let Some(preset) = preset {
        set_theme(workspace, preset)?;
    }
    println!("{}", load(workspace)?.theme.preset);
    Ok(())
}

pub fn apply_update(workspace: &Path, mut next: CascadeConfig, confirm_bypass: bool) -> Result<CascadeConfig> {
    let current = load(workspace)?;
    if next.permissions == PermissionMode::Bypass && current.permissions != PermissionMode::Bypass && !confirm_bypass {
        anyhow::bail!("bypass permissions require explicit confirmation");
    }
    crate::skills::by_mode(workspace, &next.mode)?;
    next.compact_threshold = next.compact_threshold.clamp(0.50, 0.95);
    next.context_window = next.context_window.clamp(1024, 8_388_608);
    anyhow::ensure!(
        next.keybinds.len() <= 16 && next.keybinds.iter().all(|(action, key)| action.len() <= 32 && key.len() <= 32),
        "keybinds take at most 16 entries of short names"
    );
    anyhow::ensure!(
        next.formatters.len() <= 32 && next.formatters.iter().all(|(ext, id)| ext.len() <= 16 && id.len() <= 32),
        "formatters take at most 32 entries of short names"
    );
    anyhow::ensure!(next.persona.len() <= MAX_PERSONA_BYTES, "general instructions exceed {MAX_PERSONA_BYTES} bytes");
    anyhow::ensure!(
        next.styles.len() <= 32
            && next
                .styles
                .iter()
                .all(|(name, text)| !name.trim().is_empty() && name.len() <= 64 && text.len() <= MAX_PERSONA_BYTES),
        "a response style needs a name of at most 64 characters and instructions of at most {} KB",
        MAX_PERSONA_BYTES / 1024
    );
    anyhow::ensure!(
        next.router.candidates.len() <= 64 && next.router.notes.values().all(|n| n.len() <= 500),
        "the router takes at most 64 models and notes of at most 500 characters"
    );
    anyhow::ensure!(
        [next.temperature, next.top_p, next.min_p, next.repeat_penalty, next.presence_penalty]
            .iter()
            .all(|v| v.is_finite()),
        "sampling values must be finite numbers"
    );
    next.top_k = next.top_k.min(1000);
    next.min_p = next.min_p.clamp(0.0, 1.0);
    next.repeat_penalty = next.repeat_penalty.clamp(1.0, 2.0);
    next.presence_penalty = next.presence_penalty.clamp(-2.0, 2.0);
    next.temperature = next.temperature.clamp(0.0, 2.0);
    next.top_p = next.top_p.clamp(0.0, 1.0);
    next.max_tokens = next.max_tokens.clamp(16, 32_768);
    next.theme.tidy()?;
    next.profile.tidy()?;
    crate::spaces::tidy(&mut next.spaces)?;
    if !LANGUAGES.contains(&next.language.as_str()) {
        anyhow::bail!("unsupported response language: {}", next.language);
    }
    next.network = crate::network::load(workspace)?.mode.into();
    next.plugin_grants = current.plugin_grants;
    if next.permissions == PermissionMode::Bypass {
        if confirm_bypass {
            record_bypass(workspace, true)?;
        }
    } else {
        record_bypass(workspace, false)?;
    }
    save(workspace, &next)?;
    Ok(next)
}

pub fn print_config(workspace: &Path) -> Result<()> {
    println!("{}", extras::toml::to_string_pretty(&load(workspace)?)?);
    Ok(())
}
