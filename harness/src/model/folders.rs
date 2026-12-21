//! Models that are already on disk somewhere else: folders or files the user points Cascade at, plus the places
//! other local-LLM apps keep their downloads (LM Studio, the Hugging Face cache, llama.cpp, Jan, GPT4All).
//! Nothing is copied or re-downloaded; Cascade reads the files where they are.

use super::{ModelInfo, inspect};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_DEPTH: usize = 6;
const MAX_ENTRIES: usize = 50_000;
const CACHE_FOR: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelFolders {
    #[serde(default)]
    pub paths: Vec<PathBuf>,
    #[serde(default = "yes")]
    pub auto_detect: bool,
}

impl Default for ModelFolders {
    fn default() -> Self {
        Self { paths: Vec::new(), auto_detect: true }
    }
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize)]
pub struct FolderState {
    pub path: PathBuf,
    pub source: String,
    pub exists: bool,
    pub models: usize,
}

fn file(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("model_folders.json")
}

pub fn load(workspace: &Path) -> ModelFolders {
    fs::read(file(workspace)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(workspace: &Path, folders: &ModelFolders) -> Result<()> {
    fs::create_dir_all(workspace.join(".cascade"))?;
    crate::config::write_atomic(&file(workspace), &serde_json::to_vec_pretty(folders)?)?;
    invalidate();
    Ok(())
}

/// Registers a folder or a single model file and returns the models found there.
pub fn add(workspace: &Path, path: &Path) -> Result<Vec<ModelInfo>> {
    let path = expand(path);
    let path = fs::canonicalize(&path).with_context(|| format!("{} does not exist", path.display()))?;
    if path.is_file() && !is_model_file(&path) {
        bail!("{} is not a GGUF or safetensors file", path.display());
    }
    let found = scan(&path);
    let mut folders = load(workspace);
    if !folders.paths.contains(&path) {
        folders.paths.push(path);
        save(workspace, &folders)?;
    }
    Ok(found)
}

pub fn remove(workspace: &Path, path: &Path) -> Result<()> {
    let mut folders = load(workspace);
    let canon = fs::canonicalize(expand(path)).unwrap_or_else(|_| path.to_path_buf());
    folders.paths.retain(|p| p != path && p != &canon);
    save(workspace, &folders)
}

pub fn set_auto_detect(workspace: &Path, on: bool) -> Result<()> {
    let mut folders = load(workspace);
    folders.auto_detect = on;
    save(workspace, &folders)
}

fn expand(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match (text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\")), home()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(text.trim().trim_matches('"')),
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)
}

/// Where other apps keep downloaded models, with the app's name.
pub fn known_locations() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    if let Some(p) = env("CASCADE_EXTRA_MODELS") {
        out.push(("CASCADE_EXTRA_MODELS".into(), p));
    }
    if let Some(p) = env("HUGGINGFACE_HUB_CACHE").or_else(|| env("HF_HUB_CACHE")) {
        out.push(("Hugging Face".into(), p));
    } else if let Some(p) = env("HF_HOME") {
        out.push(("Hugging Face".into(), p.join("hub")));
    }
    if let Some(p) = env("LLAMA_CACHE") {
        out.push(("llama.cpp".into(), p));
    }
    if let Some(h) = home() {
        for (name, rel) in [
            ("LM Studio", ".lmstudio/models"),
            ("LM Studio", ".cache/lm-studio/models"),
            ("Hugging Face", ".cache/huggingface/hub"),
            ("llama.cpp", ".cache/llama.cpp"),
            ("llama.cpp", "AppData/Local/llama.cpp"),
            ("Jan", "jan/models"),
            ("Jan", "AppData/Roaming/Jan/data/models"),
            ("Jan", ".config/Jan/data/models"),
            ("GPT4All", "AppData/Local/nomic.ai/GPT4All"),
            ("GPT4All", ".local/share/nomic.ai/GPT4All"),
            ("GPT4All", "Library/Application Support/nomic.ai/GPT4All"),
            ("KoboldCpp", "koboldcpp/models"),
            ("text-generation-webui", "text-generation-webui/models"),
            ("Models", "models"),
        ] {
            out.push((name.into(), h.join(rel)));
        }
    }
    out
}

fn is_model_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|x| x.to_str()) else { return false };
    if !(ext.eq_ignore_ascii_case("gguf") || ext.eq_ignore_ascii_case("safetensors")) {
        return false;
    }
    // Only the first part of a split model ("-00002-of-00004" and later parts are loaded with it).
    let stem = path.file_stem().and_then(|x| x.to_str()).unwrap_or_default();
    match stem.rsplit_once("-of-") {
        Some((head, _)) => head.rsplit('-').next().and_then(|n| n.parse::<u32>().ok()).is_none_or(|n| n <= 1),
        None => true,
    }
}

fn wanted(path: &Path) -> bool {
    if !is_model_file(path) {
        return false;
    }
    // Projector and draft files ship next to models but are not models to chat with.
    let name = path.file_name().and_then(|x| x.to_str()).unwrap_or_default().to_ascii_lowercase();
    !(name.starts_with("mmproj") || name.contains(".mmproj") || name.starts_with("ggml-vocab"))
}

fn walk(root: &Path, found: &mut dyn FnMut(PathBuf)) {
    if root.is_file() {
        found(root.to_path_buf());
        return;
    }
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut seen = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                return;
            }
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if path.is_dir() {
                if depth < MAX_DEPTH && !name.starts_with('.') && name != "node_modules" && name != "blobs" {
                    stack.push((path, depth + 1));
                }
            } else if is_model_file(&path) {
                found(path);
            }
        }
    }
}

/// Every chat model under ``root`` (a folder, searched a few levels deep, or one file); picture models and their
/// text encoders and autoencoders are left to ``crate::imagegen``.
pub fn scan(root: &Path) -> Vec<ModelInfo> {
    let mut out = Vec::new();
    walk(root, &mut |path| {
        if wanted(&path)
            && !crate::imagegen::catalog::is_picture_file(&path)
            && !crate::audiogen::is_audio_file(&path)
            && let Ok(info) = inspect(&path)
        {
            out.push(info);
        }
    });
    out
}

/// Every model file Cascade can see: its own folder, registered folders and files, and other apps' folders.
pub fn files(workspace: &Path) -> Vec<PathBuf> {
    let folders = load(workspace);
    let mut roots: Vec<PathBuf> = vec![workspace.join(".cascade").join("models")];
    roots.extend(folders.paths.iter().cloned());
    if folders.auto_detect {
        roots.extend(known_locations().into_iter().map(|(_, p)| p).filter(|p| p.is_dir()));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for root in roots {
        walk(&root, &mut |path| {
            if seen.insert(fs::canonicalize(&path).unwrap_or_else(|_| path.clone())) {
                out.push(path);
            }
        });
    }
    out
}

static CACHE: Mutex<Option<(Instant, PathBuf, Vec<ModelInfo>)>> = Mutex::new(None);

fn invalidate() {
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Models in Cascade's own folder, then registered folders and files, then other apps' folders. Each file appears
/// once; when two files share a name, later ones get a suffix so every id stays unique.
pub fn all(workspace: &Path, own: Vec<ModelInfo>) -> Vec<ModelInfo> {
    {
        let guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, ws, models)) = guard.as_ref()
            && at.elapsed() < CACHE_FOR
            && ws == workspace
            && own.iter().all(|m| models.iter().any(|x| x.path == m.path))
        {
            return models.clone();
        }
    }
    let folders = load(workspace);
    let mut roots: Vec<PathBuf> = folders.paths.clone();
    if folders.auto_detect {
        roots.extend(known_locations().into_iter().map(|(_, p)| p).filter(|p| p.is_dir()));
    }
    let mut paths = HashSet::new();
    let mut ids = HashSet::new();
    let mut out = Vec::new();
    let mut push = |mut m: ModelInfo, out: &mut Vec<ModelInfo>| {
        let key = fs::canonicalize(&m.path).unwrap_or_else(|_| m.path.clone());
        if !paths.insert(key) {
            return;
        }
        if !ids.insert(m.id.clone()) {
            let base = m.id.clone();
            let mut n = 2;
            while !ids.insert(format!("{base}-{n}")) {
                n += 1;
            }
            m.id = format!("{base}-{n}");
        }
        out.push(m);
    };
    for m in own {
        push(m, &mut out);
    }
    for root in roots {
        for m in scan(&root) {
            push(m, &mut out);
        }
    }
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), workspace.to_path_buf(), out.clone()));
    out
}

/// Registered folders and detected app folders, with how many models each holds.
pub fn states(workspace: &Path) -> Vec<FolderState> {
    let folders = load(workspace);
    let mut out: Vec<FolderState> = folders
        .paths
        .iter()
        .map(|p| FolderState {
            path: p.clone(),
            source: "added".into(),
            exists: p.exists(),
            models: if p.exists() { scan(p).len() } else { 0 },
        })
        .collect();
    if folders.auto_detect {
        for (name, p) in known_locations() {
            if p.is_dir() && !folders.paths.contains(&p) {
                let models = scan(&p).len();
                if models > 0 {
                    out.push(FolderState { path: p, source: name, exists: true, models });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_parts_after_the_first_are_skipped() {
        assert!(is_model_file(Path::new("a/model-00001-of-00003.gguf")));
        assert!(!is_model_file(Path::new("a/model-00002-of-00003.gguf")));
        assert!(is_model_file(Path::new("a/model.safetensors")));
        assert!(!is_model_file(Path::new("a/readme.md")));
        assert!(!wanted(Path::new("a/mmproj-model-f16.gguf")));
    }
}
