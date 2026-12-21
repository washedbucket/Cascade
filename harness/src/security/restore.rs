//! Restore points: the files a change is about to touch are saved first, so changed files come back and created ones
//! are removed.

use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PURPOSE: &str = "restore-point";
pub const MAX_POINTS: usize = 64;
pub const MAX_POINT_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_FILES: usize = 4096;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Saved {
    pub path: String,
    pub existed: bool,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Point {
    pub id: String,
    pub created: DateTime<Utc>,
    pub label: String,
    pub files: Vec<Saved>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connector: Option<serde_json::Value>,
    #[serde(default)]
    pub restored: bool,
}

static LOCK: Mutex<()> = Mutex::new(());

fn root(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("restore")
}

fn valid_id(id: &str) -> Result<()> {
    ensure!(id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()), "invalid restore point id");
    Ok(())
}

fn relative(workspace: &Path, target: &Path) -> Result<(PathBuf, String)> {
    let base = std::fs::canonicalize(workspace)?;
    let joined = if target.is_absolute() { target.to_path_buf() } else { base.join(target) };
    let resolved =
        crate::tools::workspace_path(&base, &joined.strip_prefix(&base).unwrap_or(&joined).to_string_lossy())
            .with_context(|| format!("{} is outside the workspace", target.display()))?;
    let rel =
        resolved.strip_prefix(&base).context("the path is outside the workspace")?.to_string_lossy().replace('\\', "/");
    ensure!(!rel.is_empty(), "the workspace root itself cannot be saved");
    ensure!(!rel.starts_with(".cascade"), "Cascade's own data is not part of restore points");
    if let Some(reason) = super::guard::sensitive_path(Path::new(&rel)) {
        bail!("{rel} is sensitive and is never copied: {reason}");
    }
    Ok((resolved, rel))
}

pub fn create(
    workspace: &Path,
    label: &str,
    targets: &[PathBuf],
    connector: Option<serde_json::Value>,
) -> Result<Point> {
    ensure!(targets.len() <= MAX_FILES, "a restore point holds at most {MAX_FILES} files");
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let id: String = crate::vault::random_bytes::<16>()?.iter().map(|b| format!("{b:02x}")).collect();
    let directory = root(workspace).join(&id);
    std::fs::create_dir_all(&directory)?;
    let key = crate::vault::master_key(workspace)?;
    let mut files = Vec::new();
    let mut total = 0u64;
    let result = (|| -> Result<()> {
        for target in targets {
            let (absolute, rel) = relative(workspace, target)?;
            if files.iter().any(|f: &Saved| f.path == rel) {
                continue;
            }
            if absolute.is_file() {
                let bytes = std::fs::metadata(&absolute)?.len();
                total += bytes;
                ensure!(total <= MAX_POINT_BYTES, "the files are larger than a restore point can hold");
                let data = extras::zeroize::Zeroizing::new(std::fs::read(&absolute)?);
                let blob = format!("{:04}", files.len());
                std::fs::write(
                    directory.join(&blob),
                    crate::vault::seal(&key, PURPOSE, &format!("{id}/{blob}"), &data)?,
                )?;
                files.push(Saved { path: rel, existed: true, bytes, blob: Some(blob) });
            } else if absolute.exists() {
                bail!("{rel} is a directory; list the files inside it instead");
            } else {
                files.push(Saved { path: rel, existed: false, bytes: 0, blob: None });
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_dir_all(&directory);
        return Err(error);
    }
    let point = Point {
        id: id.clone(),
        created: Utc::now(),
        label: label.chars().filter(|c| !c.is_control()).take(200).collect(),
        files,
        connector,
        restored: false,
    };
    write_manifest(workspace, &point)?;
    prune_locked(workspace)?;
    Ok(point)
}

fn write_manifest(workspace: &Path, point: &Point) -> Result<()> {
    let key = crate::vault::master_key(workspace)?;
    let sealed = crate::vault::seal(&key, PURPOSE, &point.id, &serde_json::to_vec(point)?)?;
    crate::config::write_atomic(&root(workspace).join(&point.id).join("manifest"), &sealed)
}

fn read_manifest(workspace: &Path, id: &str) -> Result<Point> {
    valid_id(id)?;
    let key = crate::vault::master_key(workspace)?;
    let sealed = crate::vault::read_bounded(&root(workspace).join(id).join("manifest"), 16 * 1024 * 1024)
        .with_context(|| format!("restore point {id} does not exist"))?;
    let plain = crate::vault::open(&key, PURPOSE, id, &sealed)?;
    Ok(serde_json::from_slice(&plain)?)
}

pub fn list(workspace: &Path) -> Result<Vec<Point>> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    list_locked(workspace)
}

fn list_locked(workspace: &Path) -> Result<Vec<Point>> {
    let directory = root(workspace);
    if !directory.exists() {
        return Ok(Vec::new());
    }
    let mut points: Vec<Point> = std::fs::read_dir(directory)?
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| read_manifest(workspace, &entry.file_name().to_string_lossy()).ok())
        .collect();
    points.sort_by_key(|p| std::cmp::Reverse(p.created));
    Ok(points)
}

fn prune_locked(workspace: &Path) -> Result<()> {
    let points = list_locked(workspace)?;
    for old in points.iter().skip(MAX_POINTS) {
        let _ = std::fs::remove_dir_all(root(workspace).join(&old.id));
    }
    Ok(())
}

pub fn delete(workspace: &Path, id: &str) -> Result<()> {
    valid_id(id)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let directory = root(workspace).join(id);
    ensure!(directory.exists(), "restore point {id} does not exist");
    std::fs::remove_dir_all(directory)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct Restored {
    pub point: String,
    pub undo_point: String,
    pub rewritten: Vec<String>,
    pub removed: Vec<String>,
    pub connector: Option<serde_json::Value>,
}

pub fn restore(workspace: &Path, id: &str) -> Result<Restored> {
    let point = {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        read_manifest(workspace, id)?
    };
    let targets: Vec<PathBuf> = point.files.iter().map(|f| PathBuf::from(&f.path)).collect();
    let undo = create(workspace, &format!("before restoring \"{}\"", point.label), &targets, None)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let key = crate::vault::master_key(workspace)?;
    let mut rewritten = Vec::new();
    let mut removed = Vec::new();
    for saved in &point.files {
        let (absolute, rel) = relative(workspace, Path::new(&saved.path))?;
        match (&saved.blob, saved.existed) {
            (Some(blob), true) => {
                let sealed = crate::vault::read_bounded(&root(workspace).join(id).join(blob), MAX_POINT_BYTES + 1024)?;
                let data = crate::vault::open(&key, PURPOSE, &format!("{id}/{blob}"), &sealed)?;
                if let Some(parent) = absolute.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                crate::config::write_atomic(&absolute, &data)?;
                rewritten.push(rel);
            }
            _ => {
                if absolute.is_file() {
                    std::fs::remove_file(&absolute)?;
                    removed.push(rel);
                }
            }
        }
    }
    let mut point = point;
    point.restored = true;
    write_manifest(workspace, &point)?;
    Ok(Restored { point: point.id, undo_point: undo.id, rewritten, removed, connector: point.connector })
}

pub fn snapshot(workspace: &Path, id: &str) -> Result<Vec<(String, Option<Vec<u8>>)>> {
    let point = {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        read_manifest(workspace, id)?
    };
    let key = crate::vault::master_key(workspace)?;
    let mut out = Vec::with_capacity(point.files.len());
    for saved in &point.files {
        let content = match &saved.blob {
            Some(blob) if saved.existed => {
                let sealed = crate::vault::read_bounded(&root(workspace).join(id).join(blob), MAX_POINT_BYTES + 1024)?;
                Some(crate::vault::open(&key, PURPOSE, &format!("{id}/{blob}"), &sealed)?.to_vec())
            }
            _ => None,
        };
        out.push((saved.path.clone(), content));
    }
    Ok(out)
}
