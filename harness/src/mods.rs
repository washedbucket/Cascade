//! Mods: `cascade-mod.toml` files that add model layouts, tokenizer splitting, themes, prompt fragments and assistant
//! settings without a rebuild, checked against the API level.

use crate::engine::extend::ArchProfile;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const MANIFEST: &str = "cascade-mod.toml";
pub const API_LEVEL: u32 = 1;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_ENTRIES: usize = 64;
const MAX_PROMPT_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pretokenizer {
    pub name: String,
    pub like: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub name: String,
    #[serde(default)]
    pub dark: bool,
    pub tokens: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Prompt {
    pub name: String,
    #[serde(default)]
    pub modes: Vec<String>,
    #[serde(default)]
    pub triggers: Vec<String>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    pub id: String,
    pub version: String,
    pub api: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub authors: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Engine {
    pub architecture: Vec<ArchProfile>,
    pub pretokenizer: Vec<Pretokenizer>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Ui {
    pub theme: Vec<Theme>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Assistant {
    pub prompt: Vec<Prompt>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    #[serde(rename = "mod")]
    pub meta: Meta,
    #[serde(default)]
    pub engine: Engine,
    #[serde(default)]
    pub ui: Ui,
    #[serde(default)]
    pub assistant: Assistant,
}

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub manifest: Manifest,
    pub enabled: bool,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct Catalog {
    pub available: bool,
    pub mods: Vec<Entry>,
    pub errors: Vec<String>,
}

fn identifier(value: &str) -> bool {
    crate::skills::valid_name(value)
}

fn name_like(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'{' | b'}'))
}

fn css_value(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    !value.is_empty()
        && value.len() <= 160
        && value.chars().all(|c| c.is_ascii_alphanumeric() || " #%.,()-_/'\"".contains(c))
        && !["url", "expression", "image", "import", "attr", "var("].iter().any(|bad| lower.contains(bad))
}

pub fn validate(manifest: &Manifest) -> Result<()> {
    let meta = &manifest.meta;
    ensure!(
        meta.api >= 1 && meta.api <= API_LEVEL,
        "this mod needs Cascade mod API {} but this build provides {API_LEVEL}",
        meta.api
    );
    ensure!(identifier(&meta.id), "mod id must be lowercase ASCII letters, digits, '-' or '_'");
    ensure!(!meta.version.is_empty() && meta.version.len() <= 32, "invalid mod version");
    ensure!(meta.name.len() <= 96 && meta.description.len() <= 512, "mod name or description is too long");
    ensure!(meta.authors.len() <= 16 && meta.authors.iter().all(|a| a.len() <= 96), "too many or too long authors");
    let total = manifest.engine.architecture.len()
        + manifest.engine.pretokenizer.len()
        + manifest.ui.theme.len()
        + manifest.assistant.prompt.len();
    ensure!(total <= MAX_ENTRIES, "a mod may declare at most {MAX_ENTRIES} entries");
    for arch in &manifest.engine.architecture {
        ensure!(name_like(&arch.name) && !arch.name.contains('{'), "invalid architecture name {}", arch.name);
        ensure!(
            !crate::engine::recipe::SUPPORTED.contains(&arch.name.as_str()),
            "{} is built in and cannot be replaced by a mod",
            arch.name
        );
        if let Some(like) = &arch.like {
            ensure!(
                crate::engine::recipe::SUPPORTED.contains(&like.as_str()),
                "{} is not a supported layout to borrow",
                like
            );
        }
        ensure!(
            arch.keys.len() <= 64 && arch.keys.iter().all(|(a, b)| name_like(a) && name_like(b)),
            "invalid key aliases in {}",
            arch.name
        );
        if let Some(template) = &arch.template {
            ensure!(crate::engine::chat::named(template).is_some(), "unknown chat template {template}");
        }
        ensure!(arch.tensors.len() <= 256, "too many tensor renames in {}", arch.name);
        for (from, to) in &arch.tensors {
            ensure!(name_like(from) && name_like(to), "invalid tensor rename {from} -> {to}");
            ensure!(
                from.matches("{n}").count() <= 1 && from.contains("{n}") == to.contains("{n}"),
                "tensor rename {from} -> {to} must use {{n}} on both sides or neither"
            );
        }
    }
    for pre in &manifest.engine.pretokenizer {
        ensure!(name_like(&pre.name) && name_like(&pre.like), "invalid pre-tokenizer alias {}", pre.name);
        crate::engine::pretokenize::Pretokenizer::named(Some(&pre.like))
            .with_context(|| format!("pre-tokenizer {} borrows an unknown layout", pre.name))?;
    }
    for theme in &manifest.ui.theme {
        ensure!(identifier(&theme.name), "invalid theme name {}", theme.name);
        ensure!(!theme.tokens.is_empty() && theme.tokens.len() <= 128, "theme {} needs 1 to 128 tokens", theme.name);
        for (key, value) in &theme.tokens {
            ensure!(
                key.starts_with("--")
                    && key.len() <= 48
                    && key[2..].bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                "invalid theme token {key}"
            );
            ensure!(css_value(value), "theme token {key} has a value that is not allowed");
        }
    }
    for prompt in &manifest.assistant.prompt {
        ensure!(identifier(&prompt.name), "invalid prompt name {}", prompt.name);
        ensure!(
            !prompt.text.trim().is_empty() && prompt.text.len() <= MAX_PROMPT_BYTES,
            "prompt {} must be 1 to {MAX_PROMPT_BYTES} bytes",
            prompt.name
        );
        ensure!(
            prompt.triggers.len() <= 32 && prompt.triggers.iter().all(|t| !t.trim().is_empty() && t.len() <= 48),
            "invalid triggers in prompt {}",
            prompt.name
        );
        ensure!(prompt.modes.iter().all(|m| crate::skills::valid_name(m)), "invalid mode in prompt {}", prompt.name);
    }
    Ok(())
}

pub fn parse(text: &str) -> Result<Manifest> {
    let manifest: Manifest = extras::toml::from_str(text).context("cascade-mod.toml is not a valid mod")?;
    validate(&manifest)?;
    Ok(manifest)
}

fn directory(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("mods")
}

pub fn available(workspace: &Path) -> bool {
    crate::features::enabled(workspace, "developer.mods")
}

fn enabled(workspace: &Path, id: &str) -> bool {
    crate::features::enabled(workspace, &format!("mod.{id}"))
}

pub fn catalog(workspace: &Path) -> Catalog {
    let mut mods: Vec<Entry> = Vec::new();
    let mut errors = Vec::new();
    if let Ok(entries) = fs::read_dir(directory(workspace)) {
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect();
        paths.sort();
        for path in paths {
            let read = crate::skills::read_manifest_file(&path.join(MANIFEST)).and_then(|text| parse(&text));
            match read {
                Ok(manifest) if mods.iter().any(|m| m.manifest.meta.id == manifest.meta.id) => {
                    errors.push(format!("{}: duplicate mod id {}", path.display(), manifest.meta.id))
                }
                Ok(manifest) => mods.push(Entry { enabled: enabled(workspace, &manifest.meta.id), manifest, path }),
                Err(error) => errors.push(format!("{}: {error:#}", path.display())),
            }
        }
    }
    Catalog { available: available(workspace), mods, errors }
}

pub fn theme_only(manifest: &Manifest) -> bool {
    manifest.engine.architecture.is_empty()
        && manifest.engine.pretokenizer.is_empty()
        && manifest.assistant.prompt.is_empty()
        && !manifest.ui.theme.is_empty()
}

#[derive(Debug, Clone, Serialize)]
pub struct ModTheme {
    pub module: String,
    pub name: String,
    pub dark: bool,
    pub tokens: BTreeMap<String, String>,
}

pub fn themes(workspace: &Path) -> Vec<ModTheme> {
    active(workspace)
        .into_iter()
        .flat_map(|m| {
            let module = m.meta.id.clone();
            m.ui.theme.into_iter().map(move |t| ModTheme {
                module: module.clone(),
                name: t.name,
                dark: t.dark,
                tokens: t.tokens,
            })
        })
        .collect()
}

pub fn active(workspace: &Path) -> Vec<Manifest> {
    let all = available(workspace);
    catalog(workspace)
        .mods
        .into_iter()
        .filter(|m| m.enabled && (all || theme_only(&m.manifest)))
        .map(|m| m.manifest)
        .collect()
}

pub fn activate(workspace: &Path) {
    let mut archs: Vec<ArchProfile> = Vec::new();
    let mut pres = BTreeMap::new();
    for manifest in active(workspace) {
        for arch in manifest.engine.architecture {
            if !archs.iter().any(|a| a.name == arch.name) {
                archs.push(arch);
            }
        }
        for pre in manifest.engine.pretokenizer {
            pres.entry(pre.name).or_insert(pre.like);
        }
    }
    crate::engine::extend::install(archs, pres);
}

pub fn install(workspace: &Path, source: &Path) -> Result<Manifest> {
    let meta = fs::symlink_metadata(source).with_context(|| format!("cannot read {}", source.display()))?;
    let file = if meta.is_dir() { source.join(MANIFEST) } else { source.to_path_buf() };
    let file_meta = fs::symlink_metadata(&file).with_context(|| format!("cannot read {}", file.display()))?;
    ensure!(
        file_meta.is_file() && file_meta.len() <= MAX_MANIFEST_BYTES,
        "cascade-mod.toml must be a regular file of at most {MAX_MANIFEST_BYTES} bytes"
    );
    let text = crate::skills::read_manifest_file(&file)?;
    let manifest = parse(&text)?;
    let themes_only = theme_only(&manifest);
    ensure!(
        available(workspace) || themes_only,
        "turn on Developer mode and Engine mods first; only mods that just add themes install without them"
    );
    let current = catalog(workspace);
    if current.mods.iter().any(|m| m.manifest.meta.id == manifest.meta.id) {
        bail!("a mod named {} is already installed; remove it first", manifest.meta.id);
    }
    for other in &current.mods {
        if let Some(arch) = manifest
            .engine
            .architecture
            .iter()
            .find(|a| other.manifest.engine.architecture.iter().any(|b| b.name == a.name))
        {
            bail!("architecture {} is already provided by {}", arch.name, other.manifest.meta.id);
        }
    }
    let target = directory(workspace).join(&manifest.meta.id);
    fs::create_dir_all(&target)?;
    crate::config::write_atomic(&target.join(MANIFEST), text.as_bytes())?;
    if themes_only {
        crate::features::set(workspace, &format!("mod.{}", manifest.meta.id), true)?;
    }
    activate(workspace);
    Ok(manifest)
}

pub fn remove(workspace: &Path, id: &str) -> Result<()> {
    ensure!(identifier(id), "invalid mod id");
    let target = directory(workspace).join(id);
    ensure!(target.join(MANIFEST).is_file(), "no mod named {id}");
    fs::remove_dir_all(target)?;
    activate(workspace);
    Ok(())
}

pub fn set_enabled(workspace: &Path, id: &str, on: bool) -> Result<()> {
    ensure!(identifier(id), "invalid mod id");
    crate::features::set(workspace, &format!("mod.{id}"), on)?;
    activate(workspace);
    Ok(())
}

pub fn theme(workspace: &Path, name: &str) -> Option<Theme> {
    active(workspace).into_iter().flat_map(|m| m.ui.theme).find(|t| t.name == name)
}

pub fn prompts(workspace: &Path, mode: &str, text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    active(workspace)
        .into_iter()
        .flat_map(|m| m.assistant.prompt)
        .filter(|p| p.modes.is_empty() || p.modes.iter().any(|m| m == mode))
        .filter(|p| p.triggers.is_empty() || p.triggers.iter().any(|t| lower.contains(&t.to_lowercase())))
        .map(|p| p.text)
        .collect()
}

pub const TEMPLATE: &str = r##"[mod]
id = "my-model"
version = "0.1.0"
api = 1
name = "My model"
description = "Runs the my-arch layout on the Cascade engine."

[[engine.architecture]]
name = "my-arch"
like = "qwen3"
keys = { "attention.head_count" = "num_attention_heads" }
tensors = { "blk.{n}.self_attn.q_proj.weight" = "blk.{n}.attn_q.weight" }
set = { rope = "neox", act = "silu" }
template = "chatml"

[[engine.pretokenizer]]
name = "my-pre"
like = "qwen2"

[[ui.theme]]
name = "midnight"
dark = true
tokens = { "--bg-base" = "#0b0d12", "--side-bg" = "#101319", "--panel" = "#12151c", "--text" = "#e6e8ee", "--text-3" = "#7c8394", "--line" = "rgba(230,232,238,.12)", "--hover" = "rgba(230,232,238,.06)", "--accent" = "#7aa2f7" }

[[assistant.prompt]]
name = "house-style"
modes = ["design"]
triggers = ["landing page"]
text = "Use the house type scale: 14, 16, 20, 28, 40."
"##;
