//! The assistant's tools: their modules, and the policy that maps a permission mode to what each kind of tool may do.

pub mod agent;
pub mod computer;
pub mod diagnose;
pub mod format;
pub mod native;
pub mod page;
pub mod risk;
pub mod web;
pub mod work;

use crate::config::PermissionMode;
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Read,
    Write,
    Execute,
    Network,
}

#[derive(Debug, Clone)]
pub struct ToolPolicy {
    pub read: bool,
    pub write: bool,
    pub execute: bool,
    pub network: bool,
}

impl Default for ToolPolicy {
    fn default() -> Self {
        Self { read: true, write: false, execute: false, network: false }
    }
}

impl ToolPolicy {
    pub fn for_permission(mode: PermissionMode) -> Self {
        match mode {
            PermissionMode::Plan | PermissionMode::Manual => Self::default(),
            PermissionMode::AutoAcceptEdits => Self { write: true, ..Self::default() },
            PermissionMode::Bypass => Self { write: true, execute: true, ..Self::default() },
        }
    }

    pub fn allows(&self, capability: Capability) -> bool {
        match capability {
            Capability::Read => self.read,
            Capability::Write => self.write,
            Capability::Execute => self.execute,
            Capability::Network => self.network,
        }
    }
}

pub fn workspace_path(root: &Path, relative: &str) -> Result<PathBuf> {
    let root = std::fs::canonicalize(root)?;
    let candidate = root.join(relative);
    let normalized = if candidate.exists() {
        std::fs::canonicalize(candidate)?
    } else {
        let mut existing = candidate.as_path();
        let mut missing = Vec::new();
        while !existing.exists() {
            let name = existing.file_name().ok_or_else(|| anyhow::anyhow!("invalid path"))?;
            missing.push(name.to_os_string());
            existing = existing.parent().ok_or_else(|| anyhow::anyhow!("invalid path"))?;
        }
        let mut resolved = std::fs::canonicalize(existing)?;
        for part in missing.iter().rev() {
            if part == ".." || part == "." {
                bail!("path is outside workspace");
            }
            resolved.push(part);
        }
        resolved
    };
    if !normalized.starts_with(&root) {
        bail!("path is outside workspace");
    }
    Ok(normalized)
}

const EXECUTABLE_ON_USE: &[&str] = &[
    ".git/hooks",
    ".git/config",
    ".git/info/attributes",
    ".gitmodules",
    ".vscode/tasks.json",
    ".vscode/settings.json",
    ".idea/workspace.xml",
    ".envrc",
    ".github/workflows",
];

pub fn writable_path(root: &Path, relative: &str) -> Result<PathBuf> {
    let base = std::fs::canonicalize(root)?;
    if base.parent().is_none()
        || extras::fs::home_dir().is_some_and(|home| std::fs::canonicalize(home).is_ok_and(|home| home == base))
    {
        bail!(
            "the workspace is a drive root or your home folder; open a project folder to let the assistant change files"
        );
    }
    let resolved = workspace_path(root, relative)?;
    let rel = resolved.strip_prefix(&base).unwrap_or(&resolved);
    let lowered = rel.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    if lowered == ".cascade" || lowered.starts_with(".cascade/") {
        bail!("Cascade's own settings cannot be changed by the assistant");
    }
    if let Some(hit) = EXECUTABLE_ON_USE.iter().find(|p| lowered == **p || lowered.starts_with(&format!("{p}/"))) {
        bail!("{hit} can run code when tools open the project, so the assistant may not change it");
    }
    if let Some(reason) = crate::security::guard::sensitive_path(rel) {
        bail!("{relative} is protected: {reason}");
    }
    Ok(resolved)
}

pub async fn execute(root: &Path, policy: &ToolPolicy, argv: &[String]) -> Result<(i32, String, String)> {
    if !policy.execute {
        bail!("execute capability is disabled");
    }
    let hw = crate::hardware::detect();
    let sandbox = crate::security::Sandbox {
        workspace: root.to_path_buf(),
        write: policy.write,
        network: if policy.network { crate::config::NetworkMode::Allow } else { crate::config::NetworkMode::Deny },
        memory_max_bytes: (hw.ram_available_bytes as f64 * 0.55) as u64,
        cpu_quota_percent: (hw.cpu_threads as u32 * 100).max(100),
        pids_max: 128,
    };
    let out = sandbox.command(argv)?.output().await?;
    Ok((
        out.status.code().unwrap_or(1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}
