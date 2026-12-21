//! The scrapbox: linked pages with [[bracket links]] and tags, backlinks, related pages and search, sealed on disk;
//! also where ideas from deleted chats and projects are kept.

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PURPOSE: &str = "scrapbox";
pub const MAX_PAGE_CHARS: usize = 200_000;
pub const MAX_PAGES: usize = 20_000;
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Page {
    pub title: String,
    pub text: String,
    pub created: DateTime<Utc>,
    pub updated: DateTime<Utc>,
    #[serde(default)]
    pub pinned: bool,
}

impl Page {
    pub fn links(&self) -> Vec<String> {
        links(&self.text)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Book {
    pages: BTreeMap<String, Page>,
}

fn path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("scrapbox")
}

fn load(workspace: &Path) -> Result<Book> {
    let file = path(workspace);
    if !file.exists() {
        return Ok(Book::default());
    }
    let key = crate::vault::master_key(workspace)?;
    let bytes = crate::vault::open(&key, PURPOSE, "pages", &crate::vault::read_bounded(&file, 512 << 20)?)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn save(workspace: &Path, book: &Book) -> Result<()> {
    std::fs::create_dir_all(workspace.join(".cascade"))?;
    let key = crate::vault::master_key(workspace)?;
    crate::config::write_atomic(
        &path(workspace),
        &crate::vault::seal(&key, PURPOSE, "pages", &serde_json::to_vec(book)?)?,
    )
}

pub fn normalize(title: &str) -> String {
    title.trim().replace('_', " ").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn clean_title(title: &str) -> Result<String> {
    let title: String = title
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '[' | ']'))
        .take(200)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    ensure!(!title.is_empty(), "a page needs a title");
    Ok(title)
}

pub fn links(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut in_code = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("code:") {
            in_code = line.trim_start().starts_with("```") && !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let mut rest = line;
        while let Some(open) = rest.find('[') {
            let after = &rest[open + 1..];
            let double = after.starts_with('[');
            let inner_start = if double { 1 } else { 0 };
            let Some(close) = after[inner_start..].find(']') else { break };
            let inner = &after[inner_start..inner_start + close];
            let skip = inner_start + close + if double { 2 } else { 1 };
            rest = after.get(skip..).unwrap_or("");
            let label = inner.trim();
            if label.is_empty()
                || label.starts_with("http://")
                || label.starts_with("https://")
                || label.contains("://")
                || label.starts_with(['*', '-', '/', '$', '!'])
                || label.len() > 200
            {
                continue;
            }
            let label = label.to_string();
            if !out.iter().any(|x| normalize(x) == normalize(&label)) {
                out.push(label);
            }
        }
        for word in line.split_whitespace() {
            if let Some(tag) = word
                .strip_prefix('#')
                .map(|t| t.trim_end_matches(|c: char| c.is_ascii_punctuation() && c != '_' && c != '-'))
                && !tag.is_empty()
                && tag.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
                && !out.iter().any(|x| normalize(x) == normalize(tag))
            {
                out.push(tag.to_string());
            }
        }
    }
    out
}

pub fn put(workspace: &Path, title: &str, text: &str) -> Result<Page> {
    let title = clean_title(title)?;
    ensure!(text.chars().count() <= MAX_PAGE_CHARS, "a page holds at most {MAX_PAGE_CHARS} characters");
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut book = load(workspace)?;
    let key = normalize(&title);
    let now = Utc::now();
    let text: String = text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    let page = match book.pages.get(&key) {
        Some(existing) => Page { title, text, updated: now, ..existing.clone() },
        None => {
            ensure!(book.pages.len() < MAX_PAGES, "the scrapbox holds at most {MAX_PAGES} pages");
            Page { title, text, created: now, updated: now, pinned: false }
        }
    };
    book.pages.insert(key, page.clone());
    save(workspace, &book)?;
    Ok(page)
}

pub const IDEAS_PAGE: &str = "Deleted chats and projects";
/// The tag every ideas page carries, also on pages kept before the ideas page had its current name.
pub const IDEAS_TAG: &str = "#ideas";
const MAX_IDEA_CHARS: usize = 4000;

pub fn keep_ideas(workspace: &Path, session: &crate::session::Session) -> Result<Option<Page>> {
    let scanner = crate::security::leak::Scanner::for_workspace(workspace);
    let prompts: Vec<String> = session
        .messages
        .iter()
        .filter(|m| matches!(m.role.as_str(), "user" | "you"))
        .map(|m| scanner.redact(m.content.trim()).0)
        .filter(|t| !t.is_empty())
        .collect();
    if prompts.is_empty() {
        return Ok(None);
    }
    let stamp = session.updated_at.format("%Y-%m-%d %H:%M");
    let base: String = session.title.chars().take(120).collect();
    let mut title = format!("Ideas: {base} ({stamp})");
    let existing = load(workspace)?;
    let mut n = 2;
    while existing.pages.contains_key(&normalize(&clean_title(&title)?)) {
        title = format!("Ideas: {base} ({stamp}) {n}");
        n += 1;
    }
    let what = if session.mode == "code" { "code chat" } else { "chat" };
    let mut text = format!(
        "From a deleted {what}, last used {stamp}. Only your own prompts were kept.\n[{IDEAS_PAGE}] {IDEAS_TAG}\n"
    );
    for prompt in prompts {
        let mut idea: String = prompt.chars().take(MAX_IDEA_CHARS).collect();
        if prompt.chars().count() > MAX_IDEA_CHARS {
            idea.push('…');
        }
        let quoted: Vec<String> = idea.lines().map(|l| format!("> {l}")).collect();
        let next = format!("\n{}\n", quoted.join("\n"));
        if text.chars().count() + next.chars().count() > MAX_PAGE_CHARS {
            break;
        }
        text.push_str(&next);
    }
    put(workspace, &title, &text).map(Some)
}

/// Keeps what a deleted project was about: its description, its instructions and the names of its files (not their text).
pub fn keep_project_ideas(workspace: &Path, project: &crate::projects::Project) -> Result<Option<Page>> {
    let scanner = crate::security::leak::Scanner::for_workspace(workspace);
    let description = scanner.redact(project.description.trim()).0;
    let instructions = scanner.redact(project.instructions.trim()).0;
    if description.is_empty() && instructions.is_empty() && project.files.is_empty() {
        return Ok(None);
    }
    let stamp = project.updated.format("%Y-%m-%d %H:%M");
    let base: String = project.name.chars().take(120).collect();
    let mut title = format!("Ideas: project {base} ({stamp})");
    let existing = load(workspace)?;
    let mut n = 2;
    while existing.pages.contains_key(&normalize(&clean_title(&title)?)) {
        title = format!("Ideas: project {base} ({stamp}) {n}");
        n += 1;
    }
    let quote = |t: &str| {
        t.chars()
            .take(MAX_IDEA_CHARS)
            .collect::<String>()
            .lines()
            .map(|l| format!("> {l}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut text = format!(
        "From a deleted project, last changed {stamp}. Its files' text was not kept.\n[{IDEAS_PAGE}] {IDEAS_TAG}\n"
    );
    if !description.is_empty() {
        text.push_str(&format!("\n{}\n", quote(&description)));
    }
    if !instructions.is_empty() {
        text.push_str(&format!("\nInstructions:\n{}\n", quote(&instructions)));
    }
    if !project.files.is_empty() {
        let names: Vec<String> = project.files.iter().take(200).map(|f| format!("- {}", f.name)).collect();
        text.push_str(&format!("\nFiles:\n{}\n", names.join("\n")));
    }
    put(workspace, &title, &text).map(Some)
}

/// Every page kept from a deleted chat or project, newest first.
pub fn ideas(workspace: &Path) -> Result<Vec<Page>> {
    let mut out: Vec<Page> = load(workspace)?.pages.into_values().filter(|p| p.text.contains(IDEAS_TAG)).collect();
    out.sort_by_key(|p| std::cmp::Reverse(p.created));
    Ok(out)
}

pub fn get(workspace: &Path, title: &str) -> Result<Page> {
    load(workspace)?.pages.get(&normalize(title)).cloned().with_context(|| format!("no page named {title}"))
}

pub fn rename(workspace: &Path, from: &str, to: &str, update_links: bool) -> Result<usize> {
    let to = clean_title(to)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut book = load(workspace)?;
    let mut page = book.pages.remove(&normalize(from)).with_context(|| format!("no page named {from}"))?;
    ensure!(!book.pages.contains_key(&normalize(&to)), "a page named {to} already exists");
    let old = page.title.clone();
    page.title = to.clone();
    page.updated = Utc::now();
    book.pages.insert(normalize(&to), page);
    let mut changed = 0;
    if update_links {
        for other in book.pages.values_mut() {
            let mut text = other.text.clone();
            for (a, b) in [
                (format!("[[{old}]]"), format!("[[{to}]]")),
                (format!("[{old}]"), format!("[{to}]")),
                (format!("#{}", old.replace(' ', "_")), format!("#{}", to.replace(' ', "_"))),
            ] {
                text = text.replace(&a, &b);
            }
            if text != other.text {
                other.text = text;
                changed += 1;
            }
        }
    }
    save(workspace, &book)?;
    Ok(changed)
}

pub fn delete(workspace: &Path, title: &str) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut book = load(workspace)?;
    book.pages.remove(&normalize(title)).with_context(|| format!("no page named {title}"))?;
    save(workspace, &book)
}

pub fn pin(workspace: &Path, title: &str, pinned: bool) -> Result<Page> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut book = load(workspace)?;
    let page = book.pages.get_mut(&normalize(title)).with_context(|| format!("no page named {title}"))?;
    page.pinned = pinned;
    let out = page.clone();
    save(workspace, &book)?;
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub title: String,
    pub updated: DateTime<Utc>,
    pub pinned: bool,
    pub preview: String,
    pub links: usize,
}

fn summary(page: &Page) -> Summary {
    Summary {
        title: page.title.clone(),
        updated: page.updated,
        pinned: page.pinned,
        preview: page.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(160).collect(),
        links: page.links().len(),
    }
}

pub fn list(workspace: &Path) -> Result<Vec<Summary>> {
    let mut out: Vec<Summary> = load(workspace)?.pages.values().map(summary).collect();
    out.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.updated.cmp(&a.updated)));
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct Graph {
    pub page: Option<Page>,
    pub links: Vec<Summary>,
    pub empty_links: Vec<String>,
    pub backlinks: Vec<Summary>,
    pub related: BTreeMap<String, Vec<Summary>>,
}

pub fn graph(workspace: &Path, title: &str) -> Result<Graph> {
    let book = load(workspace)?;
    let key = normalize(title);
    let page = book.pages.get(&key).cloned();
    let outgoing: Vec<String> = page.as_ref().map(|p| p.links()).unwrap_or_default();
    let mut links = Vec::new();
    let mut empty_links = Vec::new();
    for link in &outgoing {
        match book.pages.get(&normalize(link)) {
            Some(target) => links.push(summary(target)),
            None => empty_links.push(link.clone()),
        }
    }
    let backlinks: Vec<Summary> = book
        .pages
        .iter()
        .filter(|(k, p)| **k != key && p.links().iter().any(|l| normalize(l) == key))
        .map(|(_, p)| summary(p))
        .collect();
    let direct: BTreeSet<String> = links.iter().chain(backlinks.iter()).map(|s| normalize(&s.title)).collect();
    let mut related: BTreeMap<String, Vec<Summary>> = BTreeMap::new();
    for link in &outgoing {
        let hub = normalize(link);
        let peers: Vec<Summary> = book
            .pages
            .iter()
            .filter(|(k, p)| {
                **k != key && **k != hub && !direct.contains(*k) && p.links().iter().any(|l| normalize(l) == hub)
            })
            .map(|(_, p)| summary(p))
            .take(50)
            .collect();
        if !peers.is_empty() {
            related.insert(link.clone(), peers);
        }
    }
    Ok(Graph { page, links, empty_links, backlinks, related })
}

pub fn search(workspace: &Path, query: &str, limit: usize) -> Result<Vec<Summary>> {
    let book = load(workspace)?;
    let pages: Vec<&Page> = book.pages.values().collect();
    let documents: Vec<Vec<String>> =
        pages.iter().map(|p| crate::memory::words(&format!("{} {} {}", p.title, p.title, p.text))).collect();
    let needle = query.trim().to_lowercase();
    let mut hits: Vec<(f64, usize)> = crate::memory::rank(&documents, query);
    for (index, page) in pages.iter().enumerate() {
        if !needle.is_empty() && page.title.to_lowercase().contains(&needle) && !hits.iter().any(|(_, i)| *i == index) {
            hits.push((0.0, index));
        }
    }
    hits.sort_by(|a, b| {
        let title = |i: usize| pages[i].title.to_lowercase().contains(&needle);
        title(b.1).cmp(&title(a.1)).then(b.0.total_cmp(&a.0))
    });
    Ok(hits.into_iter().take(limit.clamp(1, 200)).map(|(_, i)| summary(pages[i])).collect())
}
