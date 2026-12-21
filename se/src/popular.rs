//! Site popularity from a public ranking, used to order results.

use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

pub const SOURCE: &str = "https://tranco-list.eu/top-1m.csv.zip";
pub const MAX_RANKS: usize = 1_000_000;

fn path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("se").join("popular.bin")
}

pub fn hash(domain: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in domain.trim_end_matches('.').bytes() {
        hash ^= byte.to_ascii_lowercase() as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub fn store_csv(workspace: &Path, csv: &str) -> Result<usize> {
    let mut ranked: Vec<u64> = Vec::with_capacity(MAX_RANKS.min(csv.len() / 8 + 1));
    for line in csv.lines().take(MAX_RANKS) {
        let domain = line.split(',').nth(1).unwrap_or("").trim();
        if !domain.is_empty() {
            ranked.push(hash(domain));
        }
    }
    ensure!(!ranked.is_empty(), "the ranking list is empty");
    let bytes: Vec<u8> = ranked.iter().flat_map(|h| h.to_le_bytes()).collect();
    std::fs::create_dir_all(path(workspace).parent().context("no parent directory")?)?;
    extras::fs::write_atomic(&path(workspace), &bytes)?;
    *CACHE.write().unwrap_or_else(|e| e.into_inner()) = None;
    Ok(ranked.len())
}

pub async fn update(workspace: &Path) -> Result<usize> {
    let policy = netwrd::load(workspace)?;
    let url = netwrd::compat::Url::parse(SOURCE)?;
    netwrd::check_url(&policy, &url, netwrd::Destination::Public)?;
    let response = netwrd::client(netwrd::Destination::Public)
        .get(url)
        .timeout(std::time::Duration::from_secs(180))
        .send()
        .await?;
    let body = netwrd::read_limited(netwrd::ensure_success(response).await?, 64 * 1024 * 1024).await?;
    let temporary = workspace.join(".cascade").join("se").join("popular.zip");
    std::fs::create_dir_all(temporary.parent().context("no parent directory")?)?;
    std::fs::write(&temporary, &body)?;
    let result = (|| {
        let mut archive = extras::zip::Archive::open(&temporary)?;
        let entry = archive
            .entries
            .iter()
            .find(|e| e.name.ends_with(".csv"))
            .cloned()
            .context("the ranking archive holds no CSV file")?;
        let csv = archive.read(&entry, 128 * 1024 * 1024)?;
        store_csv(workspace, &String::from_utf8_lossy(&csv))
    })();
    let _ = std::fs::remove_file(&temporary);
    result
}

struct Table {
    hashes: Vec<u64>,
    ranks: Vec<u32>,
}

type Ranks = (PathBuf, Arc<Table>);

static CACHE: RwLock<Option<Ranks>> = RwLock::new(None);

fn ranks(workspace: &Path) -> Option<Arc<Table>> {
    if let Some((cached, ranks)) = CACHE.read().unwrap_or_else(|e| e.into_inner()).as_ref()
        && cached == workspace
    {
        return Some(ranks.clone());
    }
    let bytes = std::fs::read(path(workspace)).ok()?;
    let mut pairs: Vec<(u64, u32)> = bytes
        .as_chunks::<8>()
        .0
        .iter()
        .enumerate()
        .map(|(index, chunk)| (u64::from_le_bytes(*chunk), index as u32 + 1))
        .collect();
    pairs.sort_unstable();
    pairs.dedup_by_key(|p| p.0);
    let table =
        Arc::new(Table { hashes: pairs.iter().map(|p| p.0).collect(), ranks: pairs.iter().map(|p| p.1).collect() });
    *CACHE.write().unwrap_or_else(|e| e.into_inner()) = Some((workspace.to_path_buf(), table.clone()));
    Some(table)
}

pub fn available(workspace: &Path) -> bool {
    path(workspace).exists()
}

pub fn rank(workspace: &Path, host: &str) -> Option<u32> {
    let ranks = ranks(workspace)?;
    let host = host.trim_start_matches("www.").to_ascii_lowercase();
    super::filters::host_suffixes(&host)
        .filter_map(|suffix| ranks.hashes.binary_search(&hash(suffix)).ok().map(|i| ranks.ranks[i]))
        .min()
}

pub fn within_top(workspace: &Path, host: &str, top: u32) -> bool {
    top > 0 && rank(workspace, host).is_some_and(|r| r <= top)
}
