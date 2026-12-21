//! Reloading without a restart: watches the workspace's settings, skills, plugins and features and tells listeners
//! which area changed, after the writes settle.

use anyhow::Result;
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SETTLE: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    Skills,
    Plugins,
    Features,
    Settings,
    Authorization,
    FilterLists,
    Routines,
    Models,
}

pub type Listener = Arc<dyn Fn(Vec<Area>) + Send + Sync>;

pub fn area_of(workspace: &Path, path: &Path) -> Option<Area> {
    let relative = path.strip_prefix(workspace).ok()?;
    let parts: Vec<String> =
        relative.components().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).collect();
    match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["auth.md"] => Some(Area::Authorization),
        [".cascade", "skills", ..] => Some(Area::Skills),
        [".cascade", "plugins", ..] => Some(Area::Plugins),
        [".cascade", "features.json"] => Some(Area::Features),
        [".cascade", "config.toml"]
        | [".cascade", "network.json"]
        | [".cascade", "voice.json"]
        | [".cascade", "providers.toml"] => Some(Area::Settings),
        [".cascade", "se", "lists", ..] => Some(Area::FilterLists),
        [".cascade", "routines", ..] => Some(Area::Routines),
        [".cascade", "models", ..] => Some(Area::Models),
        _ => None,
    }
}

pub fn apply(workspace: &Path, areas: &[Area]) {
    if areas.contains(&Area::FilterLists) {
        crate::se::lists::rebuild(workspace);
    }
}

pub struct Watcher {
    _inner: notify::RecommendedWatcher,
}

pub fn watch(workspace: &Path, listener: Listener) -> Result<Watcher> {
    use notify::{RecursiveMode, Watcher as _};
    let root = workspace.to_path_buf();
    let pending: Arc<Mutex<BTreeSet<Area>>> = Arc::new(Mutex::new(BTreeSet::new()));
    let flush = {
        let pending = pending.clone();
        let root = root.clone();
        let listener = listener.clone();
        move || {
            let areas: Vec<Area> =
                std::mem::take(&mut *pending.lock().unwrap_or_else(|e| e.into_inner())).into_iter().collect();
            if !areas.is_empty() {
                apply(&root, &areas);
                listener(areas);
            }
        }
    };
    let (sender, receiver) = std::sync::mpsc::channel::<()>();
    std::thread::Builder::new().name("toolkit-reload".into()).spawn(move || {
        while receiver.recv().is_ok() {
            while receiver.recv_timeout(SETTLE).is_ok() {}
            flush();
        }
    })?;
    let watch_root = root.clone();
    let mut inner = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        let Ok(event) = result else { return };
        if !matches!(
            event.kind,
            notify::EventKind::Create(_) | notify::EventKind::Modify(_) | notify::EventKind::Remove(_)
        ) {
            return;
        }
        let areas: Vec<Area> = event.paths.iter().filter_map(|p| area_of(&watch_root, p)).collect();
        if areas.is_empty() {
            return;
        }
        pending.lock().unwrap_or_else(|e| e.into_inner()).extend(areas);
        let _ = sender.send(());
    })?;
    let cascade: PathBuf = root.join(".cascade");
    std::fs::create_dir_all(&cascade)?;
    inner.watch(&cascade, RecursiveMode::Recursive)?;
    inner.watch(&root, RecursiveMode::NonRecursive)?;
    Ok(Watcher { _inner: inner })
}
