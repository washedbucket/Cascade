//! A small, local web index: Cascade's own lightweight take on the web indexes answer engines such as
//! Perplexity build. Pages Cascade reads (and sites the user asks it to crawl) are split into passages
//! and kept in compressed, encrypted segments; queries are answered with BM25 over passages, so a
//! result comes with the paragraph that answers it, and recent pages rank a little higher. Repeat
//! questions on the same topics are answered from the index first, before any search engine is
//! asked.
//!
//! Lightweight by design: only passage text is stored (no HTML, no images), deflated; near-duplicate
//! pages (same text under another URL, or a page that barely changed) are kept once, using a 64-bit
//! SimHash; the inverted index is rebuilt in memory when the index is opened, with posting lists as
//! delta-varint bytes; old pages fall out past a size cap. The crawler honours robots.txt, waits
//! between requests to the same host, and goes through the network policy like every other request.

use crate::network::fetch::{Budget, FetchOptions, Fetcher, html_to_text};
use anyhow::{Context, Result};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PURPOSE: &str = "web-index";
const PASSAGE_WORDS: usize = 110;
const MAX_PASSAGES_PER_PAGE: usize = 60;
const MAX_DOCS: usize = 40_000;
const SEGMENT_DOCS: usize = 64;
const MAX_SEGMENTS: usize = 24;
const NEAR_DUPLICATE_BITS: u32 = 3;
const K1: f32 = 1.2;
const B: f32 = 0.75;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Doc {
    pub url: String,
    pub title: String,
    /// Unix seconds when the page was read.
    pub fetched: i64,
    pub simhash: u64,
    pub passages: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub url: String,
    pub title: String,
    pub snippet: String,
    pub score: f32,
    pub fetched: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Stats {
    pub pages: usize,
    pub passages: usize,
    pub terms: usize,
    pub segments: usize,
    pub bytes_on_disk: u64,
    pub hosts: usize,
}

fn dir(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("index")
}

/// --- text -------------------------------------------------------------------------------------
const STOP: [&str; 40] = [
    "the", "a", "an", "and", "or", "of", "to", "in", "on", "for", "is", "are", "was", "were", "be", "by", "with", "as",
    "at", "it", "this", "that", "from", "but", "not", "what", "how", "why", "which", "who", "do", "does", "can", "you",
    "i", "we", "ve", "da", "de", "bir",
];

pub fn terms(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && w.chars().count() <= 40)
        .map(|w| {
            let w = w.to_lowercase();
            // Light English stemming: plural and common verb endings, only on longer words.
            if w.len() > 5 && w.ends_with("ies") {
                format!("{}y", &w[..w.len() - 3])
            } else if w.len() > 4 && w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("us") {
                w[..w.len() - 1].to_string()
            } else {
                w
            }
        })
        .filter(|w| !STOP.contains(&w.as_str()))
        .collect()
}

/// 64-bit SimHash over word shingles: near-identical texts differ in a few bits.
pub fn simhash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let words = terms(text);
    let mut weights = [0i32; 64];
    for pair in words.windows(2).take(4000) {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        pair.hash(&mut hasher);
        let h = hasher.finish();
        for (bit, weight) in weights.iter_mut().enumerate() {
            *weight += if h >> bit & 1 == 1 { 1 } else { -1 };
        }
    }
    weights.iter().enumerate().fold(0u64, |acc, (bit, w)| if *w > 0 { acc | 1 << bit } else { acc })
}

/// Splits page text into passages of about `PASSAGE_WORDS` words along paragraph lines.
pub fn passages(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut words = 0;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let count = line.split_whitespace().count();
        if words > 0 && words + count > PASSAGE_WORDS * 3 / 2 {
            out.push(std::mem::take(&mut current));
            words = 0;
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(line);
        words += count;
        if words >= PASSAGE_WORDS {
            out.push(std::mem::take(&mut current));
            words = 0;
        }
        if out.len() >= MAX_PASSAGES_PER_PAGE {
            break;
        }
    }
    if words >= 8 && out.len() < MAX_PASSAGES_PER_PAGE {
        out.push(current);
    }
    out.retain(|p| p.split_whitespace().count() >= 8);
    out
}

/// --- segments ---------------------------------------------------------------------------------
fn segment_paths(workspace: &Path) -> Vec<(u64, PathBuf)> {
    let mut out: Vec<(u64, PathBuf)> = std::fs::read_dir(dir(workspace))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let n = name.strip_prefix("seg-")?.strip_suffix(".bin")?.parse().ok()?;
            Some((n, e.path()))
        })
        .collect();
    out.sort();
    out
}

fn write_segment(workspace: &Path, number: u64, docs: &[Doc]) -> Result<()> {
    let json = serde_json::to_vec(docs)?;
    let mut encoder = extras::flate::write::DeflateEncoder::new(Vec::new(), extras::flate::Compression::new(6));
    encoder.write_all(&json)?;
    let packed = encoder.finish()?;
    let key = crate::vault::master_key(workspace)?;
    let name = format!("seg-{number:08}");
    let sealed = crate::vault::seal(&key, PURPOSE, &name, &packed)?;
    std::fs::create_dir_all(dir(workspace))?;
    crate::config::write_atomic(&dir(workspace).join(format!("{name}.bin")), &sealed)
}

fn read_segment(workspace: &Path, number: u64, path: &Path) -> Result<Vec<Doc>> {
    let sealed = crate::vault::read_bounded(path, crate::vault::MAX_SEALED_BYTES)?;
    let key = crate::vault::master_key(workspace)?;
    let packed = crate::vault::open(&key, PURPOSE, &format!("seg-{number:08}"), &sealed)?;
    let mut json = Vec::new();
    extras::flate::read::DeflateDecoder::new(packed.as_slice()).take(512 << 20).read_to_end(&mut json)?;
    Ok(serde_json::from_slice(&json)?)
}

/// --- the in-memory index ----------------------------------------------------------------------
/// Delta-varint posting list: (passage id gap, term frequency) pairs.
#[derive(Default)]
struct Postings {
    bytes: Vec<u8>,
    last: u32,
    count: u32,
}

fn put_varint(out: &mut Vec<u8>, mut value: u32) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn get_varint(bytes: &[u8], at: &mut usize) -> u32 {
    let mut value = 0u32;
    let mut shift = 0;
    while *at < bytes.len() {
        let byte = bytes[*at];
        *at += 1;
        value |= ((byte & 0x7f) as u32) << shift;
        if byte < 0x80 {
            break;
        }
        shift += 7;
    }
    value
}

impl Postings {
    fn push(&mut self, passage: u32, tf: u32) {
        put_varint(&mut self.bytes, passage - self.last);
        put_varint(&mut self.bytes, tf);
        self.last = passage;
        self.count += 1;
    }

    fn iter(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        let mut at = 0;
        let mut passage = 0;
        std::iter::from_fn(move || {
            if at >= self.bytes.len() {
                return None;
            }
            passage += get_varint(&self.bytes, &mut at);
            Some((passage, get_varint(&self.bytes, &mut at)))
        })
    }
}

pub struct Index {
    docs: Vec<Doc>,
    /// (doc, passage index within the doc, length in terms)
    passages: Vec<(u32, u16, u16)>,
    postings: HashMap<String, Postings>,
    average: f32,
    segments: usize,
}

impl Index {
    /// Builds the index from documents, newest last: a URL keeps its latest version, and a page
    /// whose text nearly matches a newer page is dropped.
    pub fn build(mut docs: Vec<Doc>, segments: usize) -> Self {
        let mut seen_urls = HashSet::new();
        let mut kept: Vec<Doc> = Vec::new();
        // Two hashes within 3 bits agree exactly on at least one of four 16-bit bands, so only
        // pages sharing a band are compared.
        let mut bands: HashMap<(u8, u16), Vec<usize>> = HashMap::new();
        let band = |hash: u64, i: u8| (i, (hash >> (i * 16)) as u16);
        while let Some(doc) = docs.pop() {
            if !seen_urls.insert(doc.url.clone()) {
                continue;
            }
            let near = (0..4u8).any(|i| {
                bands.get(&band(doc.simhash, i)).is_some_and(|list| {
                    list.iter().any(|&k| (kept[k].simhash ^ doc.simhash).count_ones() <= NEAR_DUPLICATE_BITS)
                })
            });
            if near {
                continue;
            }
            for i in 0..4u8 {
                bands.entry(band(doc.simhash, i)).or_default().push(kept.len());
            }
            kept.push(doc);
            if kept.len() >= MAX_DOCS {
                break;
            }
        }
        kept.reverse();
        let mut index = Index { docs: kept, passages: Vec::new(), postings: HashMap::new(), average: 1.0, segments };
        let mut total = 0usize;
        for (d, doc) in index.docs.iter().enumerate() {
            for (p, text) in doc.passages.iter().enumerate() {
                let id = index.passages.len() as u32;
                let mut words = terms(text);
                // The title counts towards every passage of its page, once.
                words.extend(terms(&doc.title));
                let mut tf: HashMap<&str, u32> = HashMap::new();
                for w in &words {
                    *tf.entry(w.as_str()).or_default() += 1;
                }
                for (term, count) in tf {
                    index.postings.entry(term.to_string()).or_default().push(id, count);
                }
                index.passages.push((d as u32, p as u16, words.len().min(u16::MAX as usize) as u16));
                total += words.len();
            }
        }
        index.average = (total as f32 / index.passages.len().max(1) as f32).max(1.0);
        index
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit> {
        let mut wanted = terms(query);
        wanted.sort();
        wanted.dedup();
        let n = self.passages.len() as f32;
        let mut scores: HashMap<u32, f32> = HashMap::new();
        for term in &wanted {
            let Some(list) = self.postings.get(term) else { continue };
            let idf = ((n - list.count as f32 + 0.5) / (list.count as f32 + 0.5) + 1.0).ln();
            for (passage, tf) in list.iter() {
                let length = self.passages[passage as usize].2 as f32;
                let tf = tf as f32;
                *scores.entry(passage).or_default() +=
                    idf * tf * (K1 + 1.0) / (tf + K1 * (1.0 - B + B * length / self.average));
            }
        }
        // A page scores by its best passage plus a share of its second best.
        let mut per_doc: HashMap<u32, (f32, f32, u32)> = HashMap::new();
        for (passage, score) in scores {
            let doc = self.passages[passage as usize].0;
            let entry = per_doc.entry(doc).or_insert((0.0, 0.0, passage));
            if score > entry.0 {
                *entry = (score, entry.0, passage);
            } else if score > entry.1 {
                entry.1 = score;
            }
        }
        let now = chrono::Utc::now().timestamp();
        let mut hits: Vec<Hit> = per_doc
            .into_iter()
            .map(|(doc, (best, second, passage))| {
                let d = &self.docs[doc as usize];
                let age_days = ((now - d.fetched).max(0) as f32) / 86_400.0;
                let score = (best + 0.25 * second) * (1.0 + 0.1 * (-age_days / 30.0).exp());
                let text = &d.passages[self.passages[passage as usize].1 as usize];
                Hit {
                    url: d.url.clone(),
                    title: d.title.clone(),
                    snippet: snippet(text, &wanted),
                    score,
                    fetched: d.fetched,
                }
            })
            .collect();
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        hits.truncate(limit);
        hits
    }

    pub fn stats(&self) -> Stats {
        let hosts: HashSet<&str> = self.docs.iter().filter_map(|d| d.url.split('/').nth(2)).collect();
        Stats {
            pages: self.docs.len(),
            passages: self.passages.len(),
            terms: self.postings.len(),
            segments: self.segments,
            bytes_on_disk: 0,
            hosts: hosts.len(),
        }
    }
}

fn snippet(text: &str, wanted: &[String]) -> String {
    let lower = text.to_lowercase();
    let at = wanted.iter().filter_map(|w| lower.find(w.as_str())).min().unwrap_or(0);
    let mut start = at.saturating_sub(120);
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (start + 360).min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = text[start..end].trim().to_string();
    if start > 0 {
        out.insert_str(0, "… ");
    }
    if end < text.len() {
        out.push_str(" …");
    }
    out
}

struct Cached {
    workspace: PathBuf,
    stamp: Vec<(u64, u64)>,
    index: Arc<Index>,
}

static CACHE: Mutex<Option<Cached>> = Mutex::new(None);
static WRITE: Mutex<()> = Mutex::new(());

fn stamp(workspace: &Path) -> Vec<(u64, u64)> {
    segment_paths(workspace).into_iter().map(|(n, p)| (n, std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))).collect()
}

/// Opens the index (cached until a segment changes).
pub fn open(workspace: &Path) -> Result<Arc<Index>> {
    let current = stamp(workspace);
    {
        let guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = guard.as_ref().filter(|c| c.workspace == workspace && c.stamp == current) {
            return Ok(cached.index.clone());
        }
    }
    let mut docs = Vec::new();
    let paths = segment_paths(workspace);
    for (number, path) in &paths {
        match read_segment(workspace, *number, path) {
            Ok(mut segment) => docs.append(&mut segment),
            Err(error) => eprintln!("web index: skipping {}: {error:#}", path.display()),
        }
    }
    let index = Arc::new(Index::build(docs, paths.len()));
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Cached { workspace: workspace.to_path_buf(), stamp: current, index: index.clone() });
    Ok(index)
}

pub fn search(workspace: &Path, query: &str, limit: usize) -> Result<Vec<Hit>> {
    Ok(open(workspace)?.search(query, limit))
}

pub fn stats(workspace: &Path) -> Result<Stats> {
    let mut stats = open(workspace)?.stats();
    stats.bytes_on_disk =
        segment_paths(workspace).iter().filter_map(|(_, p)| std::fs::metadata(p).ok()).map(|m| m.len()).sum();
    Ok(stats)
}

/// Adds pages to the index as a new segment, and merges segments when there are many.
pub fn add(workspace: &Path, docs: Vec<Doc>) -> Result<usize> {
    let docs: Vec<Doc> = docs.into_iter().filter(|d| !d.passages.is_empty()).collect();
    if docs.is_empty() {
        return Ok(0);
    }
    let _write = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let next = segment_paths(workspace).last().map(|(n, _)| n + 1).unwrap_or(1);
    let count = docs.len();
    for (offset, chunk) in docs.chunks(SEGMENT_DOCS).enumerate() {
        write_segment(workspace, next + offset as u64, chunk)?;
    }
    if segment_paths(workspace).len() > MAX_SEGMENTS {
        compact_locked(workspace)?;
    }
    Ok(count)
}

/// Turns a page Cascade read into a document.
pub fn document(url: &str, title: &str, text: &str) -> Doc {
    let passages = passages(text);
    Doc {
        url: url.to_string(),
        title: title.chars().take(200).collect(),
        fetched: chrono::Utc::now().timestamp(),
        simhash: simhash(text),
        passages,
    }
}

/// Records a page the assistant read, so later questions can be answered from the index.
pub fn remember(workspace: &Path, url: &str, title: &str, text: &str) {
    if !crate::features::enabled(workspace, "tool.web_index") || !url.starts_with("http") {
        return;
    }
    let _ = add(workspace, vec![document(url, title, text)]);
}

fn compact_locked(workspace: &Path) -> Result<()> {
    let paths = segment_paths(workspace);
    let mut docs = Vec::new();
    for (number, path) in &paths {
        if let Ok(mut segment) = read_segment(workspace, *number, path) {
            docs.append(&mut segment);
        }
    }
    // Keeps the deduplicated set that `Index::build` would keep.
    let kept = Index::build(docs, 0).docs;
    let next = paths.last().map(|(n, _)| n + 1).unwrap_or(1);
    let mut written = Vec::new();
    for (offset, chunk) in kept.chunks(SEGMENT_DOCS * 8).enumerate() {
        write_segment(workspace, next + offset as u64, chunk)?;
        written.push(next + offset as u64);
    }
    for (number, path) in paths {
        if !written.contains(&number) {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
}

pub fn compact(workspace: &Path) -> Result<()> {
    let _write = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    compact_locked(workspace)
}

/// Removes every page of a host (or everything when `host` is empty).
pub fn forget(workspace: &Path, host: &str) -> Result<usize> {
    let _write = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let paths = segment_paths(workspace);
    let mut docs = Vec::new();
    for (number, path) in &paths {
        if let Ok(mut segment) = read_segment(workspace, *number, path) {
            docs.append(&mut segment);
        }
    }
    let before = docs.len();
    let host = host.trim().to_ascii_lowercase();
    docs.retain(|d| {
        !host.is_empty()
            && d.url.split('/').nth(2).is_none_or(|h| {
                h.to_ascii_lowercase() != host && !h.to_ascii_lowercase().ends_with(&format!(".{host}"))
            })
    });
    let removed = before - docs.len();
    for (_, path) in paths {
        let _ = std::fs::remove_file(path);
    }
    for (offset, chunk) in docs.chunks(SEGMENT_DOCS * 8).enumerate() {
        write_segment(workspace, 1 + offset as u64, chunk)?;
    }
    Ok(removed)
}

/// --- crawling ---------------------------------------------------------------------------------
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrawlOptions {
    pub max_pages: usize,
    pub max_depth: usize,
    /// Stay on the seeds' hosts.
    pub same_site: bool,
    /// Pause between two requests to one host.
    pub delay_ms: u64,
}

impl Default for CrawlOptions {
    fn default() -> Self {
        Self { max_pages: 50, max_depth: 2, same_site: true, delay_ms: 1000 }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CrawlReport {
    pub indexed: usize,
    pub skipped: usize,
    pub blocked_by_robots: usize,
    pub failed: Vec<String>,
}

#[derive(Default)]
struct Robots {
    disallow: Vec<String>,
    allow: Vec<String>,
}

impl Robots {
    fn parse(text: &str) -> Self {
        let mut robots = Robots::default();
        let mut applies = false;
        let mut in_group = false;
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some((key, value)) = line.split_once(':') else { continue };
            let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
            match key.as_str() {
                "user-agent" => {
                    if !in_group {
                        applies = false;
                    }
                    in_group = true;
                    let agent = value.to_ascii_lowercase();
                    applies |= agent == "*" || agent.contains("cascade");
                }
                "disallow" if applies && !value.is_empty() => robots.disallow.push(value.to_string()),
                "allow" if applies && !value.is_empty() => robots.allow.push(value.to_string()),
                _ => in_group = false,
            }
            if key == "disallow" || key == "allow" {
                in_group = false;
            }
        }
        robots
    }

    fn allows(&self, path: &str) -> bool {
        let longest = |rules: &[String]| {
            rules.iter().filter(|r| path.starts_with(r.trim_end_matches('*'))).map(|r| r.len()).max()
        };
        match (longest(&self.disallow), longest(&self.allow)) {
            (Some(d), Some(a)) => a >= d,
            (Some(_), None) => false,
            _ => true,
        }
    }
}

fn title_of(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let Some(start) = lower.find("<title") else { return String::new() };
    let Some(open) = lower[start..].find('>') else { return String::new() };
    let from = start + open + 1;
    let to = lower[from..].find("</title").map(|e| from + e).unwrap_or(from);
    html_to_text(&html[from..to]).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn links(base: &url::Url, html: &str) -> Vec<url::Url> {
    let mut out = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut at = 0;
    while let Some(found) = lower[at..].find("href=") {
        let start = at + found + 5;
        at = start;
        let rest = &html[start..];
        let (quote, body) = match rest.chars().next() {
            Some(q @ ('"' | '\'')) => (Some(q), &rest[1..]),
            _ => (None, rest),
        };
        let end = match quote {
            Some(q) => body.find(q),
            None => body.find(|c: char| c.is_whitespace() || c == '>'),
        };
        let Some(end) = end else { continue };
        let raw = body[..end].replace("&amp;", "&");
        if let Ok(mut link) = base.join(&raw) {
            link.set_fragment(None);
            let path = link.path().to_ascii_lowercase();
            let binary = [
                ".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".pdf", ".zip", ".gz", ".mp4", ".mp3", ".css", ".js",
                ".ico", ".woff", ".woff2", ".exe", ".dmg",
            ]
            .iter()
            .any(|e| path.ends_with(e));
            if matches!(link.scheme(), "http" | "https") && !binary {
                out.push(link);
            }
        }
        if out.len() >= 400 {
            break;
        }
    }
    out
}

/// Crawls from the seed URLs breadth first and indexes what it reads.
pub async fn crawl(workspace: &Path, seeds: &[String], options: &CrawlOptions) -> Result<CrawlReport> {
    let policy = crate::network::load(workspace)?;
    let max_pages = options.max_pages.clamp(1, 2000);
    let fetch = FetchOptions {
        max_bytes: 1 << 20,
        text_only: true,
        extract_text: false,
        default_freshness: Duration::from_secs(3600),
        honor_server_freshness: true,
        cache: false,
    };
    let fetcher =
        Fetcher::new(workspace, policy.clone(), fetch, Arc::new(Budget::new(max_pages as u64 * 2 + 64, 512 << 20)));
    let mut queue: VecDeque<(url::Url, usize)> = VecDeque::new();
    let mut hosts: HashSet<String> = HashSet::new();
    for seed in seeds {
        let url = crate::network::fetch::canonical(seed).with_context(|| format!("{seed} is not a web address"))?;
        hosts.insert(url.host_str().unwrap_or_default().to_string());
        queue.push_back((url, 0));
    }
    let mut seen: HashSet<String> = queue.iter().map(|(u, _)| u.to_string()).collect();
    let mut robots: HashMap<String, Robots> = HashMap::new();
    let mut last: HashMap<String, Instant> = HashMap::new();
    let mut report = CrawlReport::default();
    let mut batch = Vec::new();
    let mut fetched = 0;
    while let Some((url, depth)) = queue.pop_front() {
        if fetched >= max_pages {
            break;
        }
        let host = url.host_str().unwrap_or_default().to_string();
        if !robots.contains_key(&host) {
            let text = match url.join("/robots.txt") {
                Ok(robots_url) => fetcher.get(robots_url.as_str()).await.map(|p| p.text).unwrap_or_default(),
                Err(_) => String::new(),
            };
            robots.insert(host.clone(), Robots::parse(&text));
            last.insert(host.clone(), Instant::now());
        }
        if !robots[&host].allows(url.path()) {
            report.blocked_by_robots += 1;
            continue;
        }
        if let Some(previous) = last.get(&host) {
            let wait = Duration::from_millis(options.delay_ms).saturating_sub(previous.elapsed());
            tokio::time::sleep(wait).await;
        }
        last.insert(host.clone(), Instant::now());
        fetched += 1;
        let page = match fetcher.get(url.as_str()).await {
            Ok(page) => page,
            Err(error) => {
                report.failed.push(format!("{url}: {error:#}"));
                continue;
            }
        };
        let html = page.text;
        let is_html = page.content_type.contains("html") || html.trim_start().starts_with('<');
        let text = if is_html { html_to_text(&html) } else { html.clone() };
        let doc = document(&page.final_url, &if is_html { title_of(&html) } else { String::new() }, &text);
        if doc.passages.is_empty() {
            report.skipped += 1;
        } else {
            batch.push(doc);
        }
        if is_html && depth < options.max_depth {
            let base = url::Url::parse(&page.final_url).unwrap_or(url);
            for link in links(&base, &html) {
                let same = link.host_str().is_some_and(|h| hosts.contains(h));
                if (options.same_site && !same) || !crate::network::allowed(&policy, &link) {
                    continue;
                }
                if seen.insert(link.to_string()) {
                    queue.push_back((link, depth + 1));
                }
            }
        }
        if batch.len() >= SEGMENT_DOCS {
            report.indexed += add(workspace, std::mem::take(&mut batch))?;
        }
    }
    report.indexed += add(workspace, batch)?;
    Ok(report)
}

/// --- command line -----------------------------------------------------------------------------
#[derive(Subcommand, Debug)]
pub enum IndexCommand {
    /// Crawl from one or more URLs and index the pages.
    #[doc = " Crawl from one or more URLs and index the pages."]
    Crawl {
        urls: Vec<String>,
        #[arg(long, default_value_t = 50)]
        pages: usize,
        #[arg(long, default_value_t = 2)]
        depth: usize,
        /// Follow links to other sites too.
        #[doc = " Follow links to other sites too."]
        #[arg(long)]
        any_site: bool,
    },
    /// Search the local index.
    #[doc = " Search the local index."]
    Search {
        query: Vec<String>,
    },
    Stats,
    /// Merge segments and drop superseded pages.
    #[doc = " Merge segments and drop superseded pages."]
    Compact,
    /// Remove a host's pages, or everything with --all.
    #[doc = " Remove a host's pages, or everything with --all."]
    Forget {
        host: Option<String>,
        #[arg(long)]
        all: bool,
    },
}

pub async fn handle(workspace: &Path, command: IndexCommand) -> Result<()> {
    match command {
        IndexCommand::Crawl { urls, pages, depth, any_site } => {
            anyhow::ensure!(!urls.is_empty(), "give at least one URL to start from");
            let report = crawl(
                workspace,
                &urls,
                &CrawlOptions { max_pages: pages, max_depth: depth, same_site: !any_site, ..Default::default() },
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        IndexCommand::Search { query } => {
            for hit in search(workspace, &query.join(" "), 10)? {
                println!("{:.2}  {}\n      {}\n      {}\n", hit.score, hit.title, hit.url, hit.snippet);
            }
        }
        IndexCommand::Stats => println!("{}", serde_json::to_string_pretty(&stats(workspace)?)?),
        IndexCommand::Compact => compact(workspace)?,
        IndexCommand::Forget { host, all } => {
            anyhow::ensure!(all || host.is_some(), "name a host, or pass --all");
            println!("removed {} pages", forget(workspace, if all { "" } else { host.as_deref().unwrap_or("") })?);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(url: &str, title: &str, body: &str) -> Doc {
        document(url, title, body)
    }

    const RUST: &str = "Rust ownership rules\nEach value in Rust has an owner. There can only be one owner at a time. When the owner goes out of scope, the value will be dropped. Borrowing lets code use a value without taking ownership, through shared references or one mutable reference, checked by the borrow checker at compile time so data races cannot happen.";
    const BREAD: &str = "Sourdough bread at home\nMix flour, water and a lively starter, rest the dough for an hour, then fold it every thirty minutes. Shape the loaf, proof it overnight in the fridge and bake it in a very hot covered pot for a crisp crust and an open crumb.";

    #[test]
    fn passages_rank_by_bm25_and_duplicates_are_kept_once() {
        let docs = vec![
            page("https://doc.rust-lang.org/book/ownership", "Ownership", RUST),
            page("https://bake.example/sourdough", "Sourdough", BREAD),
            page("https://mirror.example/rust-ownership", "Ownership (mirror)", RUST),
        ];
        let index = Index::build(docs, 1);
        assert_eq!(index.stats().pages, 2, "the mirror is a near duplicate");
        let hits = index.search("who owns a value when borrowing in rust", 5);
        assert!(hits[0].url.contains("ownership"), "{hits:?}");
        assert!(hits[0].snippet.to_lowercase().contains("owner"));
        let bread = index.search("how to bake sourdough loaf", 5);
        assert_eq!(bread[0].url, "https://bake.example/sourdough");
        assert!(index.search("quantum chromodynamics", 5).is_empty());
    }

    #[test]
    fn segments_are_encrypted_and_survive_reopening() {
        let dir = extras::tmp::tempdir().unwrap();
        let ws = dir.path();
        assert_eq!(add(ws, vec![page("https://bake.example/sourdough", "Sourdough", BREAD)]).unwrap(), 1);
        assert_eq!(add(ws, vec![page("https://doc.rust-lang.org/book/ownership", "Ownership", RUST)]).unwrap(), 1);
        let raw = std::fs::read(&segment_paths(ws)[0].1).unwrap();
        assert!(crate::vault::is_sealed(&raw));
        assert!(!raw.windows(9).any(|w| w == b"sourdough"));
        assert_eq!(stats(ws).unwrap().pages, 2);
        assert_eq!(search(ws, "starter dough", 3).unwrap()[0].title, "Sourdough");
        compact(ws).unwrap();
        assert_eq!(segment_paths(ws).len(), 1);
        assert_eq!(forget(ws, "bake.example").unwrap(), 1);
        assert_eq!(stats(ws).unwrap().pages, 1);
    }

    #[test]
    fn robots_and_links() {
        let robots =
            Robots::parse("User-agent: *\nDisallow: /private\nAllow: /private/ok\n\nUser-agent: other\nDisallow: /");
        assert!(robots.allows("/public"));
        assert!(!robots.allows("/private/x"));
        assert!(robots.allows("/private/ok/page"));
        let base = url::Url::parse("https://a.example/docs/").unwrap();
        let found = links(
            &base,
            r#"<a href="intro.html#top">x</a><a href='/b'>b</a><a href=https://c.example/z>c</a><img src=x.png><a href="logo.png">l</a><a href="mailto:x@y">m</a>"#,
        );
        let found: Vec<String> = found.iter().map(|u| u.to_string()).collect();
        assert_eq!(found, vec!["https://a.example/docs/intro.html", "https://a.example/b", "https://c.example/z"]);
        assert_eq!(title_of("<html><head><title> A &amp; B </title></head>"), "A & B");
    }

    #[test]
    fn postings_round_trip() {
        let mut list = Postings::default();
        for (p, tf) in [(0, 1), (5, 2), (300, 7), (70_000, 1)] {
            list.push(p, tf);
        }
        assert_eq!(list.iter().collect::<Vec<_>>(), vec![(0, 1), (5, 2), (300, 7), (70_000, 1)]);
    }
}
