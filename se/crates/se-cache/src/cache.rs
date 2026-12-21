//! A small, short-lived cache of search results.

use extras::sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const TTL: Duration = Duration::from_secs(30 * 60);
pub const MAX_ENTRIES: usize = 256;
const MAX_ENTRY_BYTES: u64 = 4 * 1024 * 1024;

fn directory(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("se").join("cache")
}

pub fn key(parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part.as_bytes());
        hash.update([0x1f]);
    }
    hash.finalize().iter().take(20).map(|b| format!("{b:02x}")).collect()
}

pub fn get(workspace: &Path, key: &str) -> Option<Vec<u8>> {
    let path = directory(workspace).join(key);
    let meta = std::fs::metadata(&path).ok()?;
    let fresh =
        meta.modified().ok().and_then(|m| SystemTime::now().duration_since(m).ok()).is_some_and(|age| age < TTL);
    if !fresh {
        let _ = std::fs::remove_file(&path);
        return None;
    }
    let sealed = extras::vault::read_bounded(&path, MAX_ENTRY_BYTES).ok()?;
    let master = extras::vault::master_key(workspace).ok()?;
    let compressed = extras::vault::open(&master, "se-cache", key, &sealed).ok()?;
    let mut out = Vec::new();
    extras::flate::read::DeflateDecoder::new(&compressed[..]).take(MAX_ENTRY_BYTES * 8).read_to_end(&mut out).ok()?;
    Some(out)
}

pub fn put(workspace: &Path, key: &str, value: &[u8]) {
    let stored: anyhow::Result<()> = (|| {
        let mut encoder = extras::flate::write::DeflateEncoder::new(Vec::new(), extras::flate::Compression::fast());
        encoder.write_all(value)?;
        let compressed = encoder.finish()?;
        anyhow::ensure!(compressed.len() as u64 <= MAX_ENTRY_BYTES, "too large to cache");
        let master = extras::vault::master_key(workspace)?;
        let sealed = extras::vault::seal(&master, "se-cache", key, &compressed)?;
        std::fs::create_dir_all(directory(workspace))?;
        extras::fs::write_atomic(&directory(workspace).join(key), &sealed)?;
        prune(workspace);
        Ok(())
    })();
    drop(stored);
}

fn prune(workspace: &Path) {
    let Ok(entries) = std::fs::read_dir(directory(workspace)) else { return };
    let mut files: Vec<(SystemTime, PathBuf)> =
        entries.filter_map(|e| e.ok()).filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    if files.len() <= MAX_ENTRIES {
        return;
    }
    files.sort_by_key(|(time, _)| *time);
    for (_, path) in files.iter().take(files.len() - MAX_ENTRIES) {
        let _ = std::fs::remove_file(path);
    }
}

pub fn clear(workspace: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(directory(workspace)) else { return 0 };
    entries.filter_map(|e| e.ok()).filter(|e| std::fs::remove_file(e.path()).is_ok()).count()
}
