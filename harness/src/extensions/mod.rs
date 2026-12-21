//! Plugins: manifests with prompt commands and declared permissions, the built-in ones and custom ones from the
//! workspace, checked so they cannot claim unknown permissions or shadow built-in tools. Every installed plugin's
//! files are fingerprinted, so a plugin changed behind Cascade's back is refused until the user approves it again.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const KNOWN_PERMISSIONS: [&str; 4] = ["workspace.read", "workspace.write", "process.sandbox", "network.policy"];

pub const MAX_PROMPTS: usize = 32;
pub const MAX_TEMPLATE_BYTES: usize = 8 * 1024;

const BUILTIN_SOURCES: [&str; 18] = [
    include_str!("../../plugins/builtin/assistant/plugin.yaml"),
    include_str!("../../plugins/builtin/graph/plugin.yaml"),
    include_str!("../../plugins/builtin/filesystem/plugin.yaml"),
    include_str!("../../plugins/builtin/git/plugin.yaml"),
    include_str!("../../plugins/builtin/terminal/plugin.yaml"),
    include_str!("../../plugins/builtin/browser/plugin.yaml"),
    include_str!("../../plugins/builtin/document/plugin.yaml"),
    include_str!("../../plugins/builtin/vision/plugin.yaml"),
    include_str!("../../plugins/builtin/design/plugin.yaml"),
    include_str!("../../plugins/builtin/study/plugin.yaml"),
    include_str!("../../plugins/builtin/method/plugin.yaml"),
    include_str!("../../plugins/builtin/engineering/plugin.yaml"),
    include_str!("../../plugins/builtin/data/plugin.yaml"),
    include_str!("../../plugins/builtin/productivity/plugin.yaml"),
    include_str!("../../plugins/builtin/research/plugin.yaml"),
    include_str!("../../plugins/builtin/business/plugin.yaml"),
    include_str!("../../plugins/builtin/office/plugin.yaml"),
    include_str!("../../plugins/builtin/develop/plugin.yaml"),
];

/// `version: 1` is a number to the YAML reader; manifests may write it with or without quotes.
fn text_or_number<'de, D: serde::Deserializer<'de>>(de: D) -> std::result::Result<String, D::Error> {
    match serde_json::Value::deserialize(de)? {
        serde_json::Value::String(text) => Ok(text),
        serde_json::Value::Number(number) => Ok(number.to_string()),
        _ => Err(serde::de::Error::custom("expected a text or a number")),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    pub name: String,
    #[serde(deserialize_with = "text_or_number")]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub commands: Vec<String>,
    #[serde(default)]
    pub prompts: Vec<PromptCommand>,
    #[serde(default, skip_deserializing)]
    pub builtin: bool,
}

const INTEGRITY: &str = "integrity.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptCommand {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub argument: String,
    pub template: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PluginCatalog {
    pub plugins: Vec<PluginManifest>,
    pub errors: Vec<String>,
}

fn valid_identifier(value: &str, dotted: bool) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_' || (dotted && b == b'.'))
        && (!dotted || (value.contains('.') && !value.starts_with('.') && !value.ends_with('.')))
}

pub fn validate(manifest: &PluginManifest) -> Result<()> {
    if !valid_identifier(&manifest.name, false) {
        bail!("plugin name must be lowercase ASCII with '-' or '_'");
    }
    if manifest.version.is_empty() || manifest.version.len() > 32 {
        bail!("invalid plugin version");
    }
    if manifest.description.len() > 512 {
        bail!("plugin description exceeds 512 bytes");
    }
    if let Some(tool) = manifest.tools.iter().find(|x| !valid_identifier(x, true)) {
        bail!("invalid plugin tool name: {tool}");
    }
    if let Some(command) = manifest.commands.iter().find(|x| !valid_identifier(x, false)) {
        bail!("invalid plugin command name: {command}");
    }
    if let Some(permission) = manifest.permissions.iter().find(|x| !KNOWN_PERMISSIONS.contains(&x.as_str())) {
        bail!("unknown plugin permission: {permission}");
    }
    if manifest.prompts.len() > MAX_PROMPTS {
        bail!("a plugin can define at most {MAX_PROMPTS} prompt commands");
    }
    let mut seen = HashSet::new();
    for prompt in &manifest.prompts {
        if !valid_identifier(&prompt.name, false) || !seen.insert(prompt.name.as_str()) {
            bail!("invalid or repeated prompt command name: {}", prompt.name);
        }
        if prompt.template.trim().is_empty() || prompt.template.len() > MAX_TEMPLATE_BYTES {
            bail!("prompt command {} needs a template of at most {MAX_TEMPLATE_BYTES} bytes", prompt.name);
        }
        if prompt.description.len() > 256 || prompt.argument.len() > 64 {
            bail!("prompt command {} has too long a description or argument hint", prompt.name);
        }
    }
    Ok(())
}

/// SHA-256 of every file a plugin installs, written at install time.
fn fingerprints(folder: &Path) -> Result<std::collections::BTreeMap<String, String>> {
    use extras::sha2::{Digest, Sha256};
    let mut out = std::collections::BTreeMap::new();
    for entry in fs::read_dir(folder)?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == INTEGRITY || !entry.file_type()?.is_file() {
            continue;
        }
        let digest: String = Sha256::digest(fs::read(entry.path())?).iter().map(|b| format!("{b:02x}")).collect();
        out.insert(name, digest);
    }
    Ok(out)
}

fn seal(folder: &Path) -> Result<()> {
    fs::write(folder.join(INTEGRITY), serde_json::to_string_pretty(&fingerprints(folder)?)?)?;
    Ok(())
}

/// Fails when an installed plugin's files differ from what was installed (added, removed or edited).
pub fn verify(folder: &Path) -> Result<()> {
    let recorded: std::collections::BTreeMap<String, String> = serde_json::from_str(
        &fs::read_to_string(folder.join(INTEGRITY)).context("the plugin has no fingerprint record")?,
    )?;
    let current = fingerprints(folder)?;
    if recorded != current {
        let changed: Vec<&String> = current
            .keys()
            .chain(recorded.keys())
            .filter(|k| recorded.get(*k) != current.get(*k))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        bail!("files changed since install: {}", changed.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "));
    }
    Ok(())
}

/// Accepts an installed plugin's current files after the user reviewed a change.
pub fn approve(workspace: &Path, name: &str) -> Result<()> {
    if !crate::skills::valid_name(name) {
        bail!("invalid plugin name");
    }
    let folder = workspace.join(".cascade").join("plugins").join(name);
    if !folder.is_dir() {
        bail!("no installed plugin named {name}");
    }
    read_manifest(&folder.join("plugin.yaml"))?;
    seal(&folder)
}

pub fn builtin() -> Vec<PluginManifest> {
    let mut value: Vec<PluginManifest> = BUILTIN_SOURCES
        .iter()
        .map(|source| {
            let mut manifest: PluginManifest =
                extras::yaml::from_str(source).expect("built-in plugin manifests are valid YAML");
            manifest.builtin = true;
            manifest
        })
        .collect();
    value.sort_by(|a, b| a.name.cmp(&b.name));
    value
}

fn read_manifest(path: &Path) -> Result<PluginManifest> {
    let mut manifest: PluginManifest = extras::yaml::from_str(&crate::skills::read_manifest_file(path)?)?;
    manifest.builtin = false;
    validate(&manifest)?;
    Ok(manifest)
}

fn check_collisions(manifest: &PluginManifest, existing: &[PluginManifest]) -> Result<()> {
    for other in existing {
        if other.name == manifest.name {
            bail!("plugin name is already in use: {}", manifest.name);
        }
        if let Some(tool) = manifest.tools.iter().find(|t| other.tools.contains(t)) {
            bail!("plugin tool {tool} is already provided by {}", other.name);
        }
        if let Some(command) = manifest.commands.iter().find(|c| other.commands.contains(c)) {
            bail!("plugin command {command} is already provided by {}", other.name);
        }
        if let Some(prompt) = manifest.prompts.iter().find(|p| other.prompts.iter().any(|o| o.name == p.name)) {
            bail!("prompt command /{} is already provided by {}", prompt.name, other.name);
        }
    }
    Ok(())
}

pub fn catalog(workspace: &Path) -> PluginCatalog {
    let mut plugins = builtin();
    let mut errors = Vec::new();
    let dir = workspace.join(".cascade").join("plugins");
    if let Ok(entries) = fs::read_dir(&dir) {
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect();
        paths.sort();
        for path in paths {
            // Plugins installed before fingerprints existed get theirs on first sight.
            if !path.join(INTEGRITY).exists() {
                let _ = seal(&path);
            }
            match verify(&path)
                .context("refused until approved again")
                .and_then(|_| read_manifest(&path.join("plugin.yaml")))
                .and_then(|m| check_collisions(&m, &plugins).map(|_| m))
            {
                Ok(manifest) => plugins.push(manifest),
                Err(error) => errors.push(format!("{}: {error:#}", path.display())),
            }
        }
    }
    PluginCatalog { plugins, errors }
}

pub fn remove(workspace: &Path, name: &str) -> Result<()> {
    if !crate::skills::valid_name(name) {
        bail!("invalid plugin name");
    }
    let target = workspace.join(".cascade").join("plugins").join(name);
    if !target.is_dir() {
        bail!("no installed plugin named {name}");
    }
    fs::remove_dir_all(target)?;
    Ok(())
}

pub fn custom(workspace: &Path) -> Result<Vec<PluginManifest>> {
    Ok(catalog(workspace).plugins.into_iter().filter(|p| !p.builtin).collect())
}

pub fn all(workspace: &Path) -> Result<Vec<PluginManifest>> {
    Ok(catalog(workspace).plugins)
}

pub fn known_tools(workspace: &Path) -> HashSet<String> {
    catalog(workspace).plugins.into_iter().flat_map(|p| p.tools).collect()
}

pub fn granted_permissions(workspace: &Path, manifest: &PluginManifest) -> Vec<String> {
    if manifest.builtin {
        return manifest.permissions.clone();
    }
    if !crate::features::enabled(workspace, &format!("plugin.{}", manifest.name)) {
        return Vec::new();
    }
    let grants = crate::config::load(workspace)
        .map(|c| c.plugin_grants.get(&manifest.name).cloned().unwrap_or_default())
        .unwrap_or_default();
    manifest.permissions.iter().filter(|p| grants.contains(p)).cloned().collect()
}

pub fn install_local(workspace: &Path, source: &Path) -> Result<PathBuf> {
    let source_meta = fs::symlink_metadata(source).with_context(|| format!("cannot read {}", source.display()))?;
    if !source_meta.is_dir() {
        bail!("plugin source must be a directory");
    }
    let manifest_path = source.join("plugin.yaml");
    let manifest = read_manifest(&manifest_path)?;
    check_collisions(&manifest, &catalog(workspace).plugins)?;
    let target = workspace.join(".cascade").join("plugins").join(&manifest.name);
    if target.exists() {
        bail!("plugin already exists: {}", manifest.name);
    }
    fs::create_dir_all(&target)?;
    fs::write(target.join("plugin.yaml"), crate::skills::read_manifest_file(&manifest_path)?)?;
    let skill = source.join("SKILL.md");
    if skill.is_file() {
        fs::write(target.join("SKILL.md"), crate::skills::read_manifest_file(&skill)?)?;
    }
    seal(&target)?;
    Ok(target)
}

#[cfg(test)]
mod builtin_tests {
    use super::*;

    #[test]
    fn builtin_plugins_are_valid_and_commands_are_unique() {
        let mut seen = HashSet::new();
        for plugin in builtin() {
            validate(&plugin).unwrap();
            for prompt in &plugin.prompts {
                assert!(seen.insert(prompt.name.clone()), "/{} is defined twice", prompt.name);
            }
        }
    }
}
