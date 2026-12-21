//! The routine runtime: a background task that sleeps until the next routine is due, reacts to events, runs steps and
//! parks risky ones for approval.

use super::{Event, Notifier, Routine, Trigger, execute, list, mark_ran, next_due};
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LONGEST_SLEEP: Duration = Duration::from_secs(6 * 3600);
const FILE_DEBOUNCE: Duration = Duration::from_millis(600);
/// How often Tags looks for new mentions and Lookout looks whether a check is due.
const COMPANION_PASS: Duration = Duration::from_secs(30);

struct Inner {
    workspace: PathBuf,
    wake: tokio::sync::Notify,
    stopped: AtomicBool,
    notifier: Option<Notifier>,
    running: Mutex<HashSet<String>>,
    rate: Mutex<HashMap<String, Vec<Instant>>>,
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
}

#[derive(Clone)]
pub struct Runtime {
    inner: Arc<Inner>,
}

impl Runtime {
    pub fn start(workspace: &Path, notifier: Option<Notifier>) -> Self {
        let inner = Arc::new(Inner {
            workspace: workspace.to_path_buf(),
            wake: tokio::sync::Notify::new(),
            stopped: AtomicBool::new(false),
            notifier,
            running: Mutex::new(HashSet::new()),
            rate: Mutex::new(HashMap::new()),
            watcher: Mutex::new(None),
        });
        let runtime = Self { inner };
        let scheduler = runtime.clone();
        tokio::spawn(async move { scheduler.schedule().await });
        let companions = runtime.clone();
        tokio::spawn(async move { companions.companions().await });
        runtime.sync_watcher();
        runtime.emit(Event::new("app.start", "", serde_json::Value::Null));
        runtime
    }

    pub fn reload(&self) {
        self.sync_watcher();
        self.inner.wake.notify_one();
    }

    pub fn stop(&self) {
        self.inner.stopped.store(true, Ordering::SeqCst);
        *self.inner.watcher.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.inner.wake.notify_one();
    }

    pub fn running(&self) -> Vec<String> {
        self.inner.running.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }

    async fn schedule(self) {
        loop {
            if self.inner.stopped.load(Ordering::SeqCst) {
                return;
            }
            let routines = list(&self.inner.workspace).unwrap_or_default();
            let now = Utc::now();
            match next_due(&routines, now) {
                Some((at, ids)) if at <= now => {
                    for id in ids {
                        let _ = mark_ran(&self.inner.workspace, &id, now);
                        if let Some(routine) = routines.iter().find(|r| r.id == id) {
                            self.launch(routine.clone(), "schedule".into(), None);
                        }
                    }
                }
                Some((at, _)) => {
                    let wait = (at - now).to_std().unwrap_or_default().min(LONGEST_SLEEP);
                    tokio::select! {
                        _ = tokio::time::sleep(wait) => {}
                        _ = self.inner.wake.notified() => {}
                    }
                }
                None => {
                    tokio::select! {
                        _ = tokio::time::sleep(LONGEST_SLEEP) => {}
                        _ = self.inner.wake.notified() => {}
                    }
                }
            }
        }
    }

    /// Lookout's checks when due and Tags' passes over new mentions, while their features are on.
    async fn companions(self) {
        let workspace = self.inner.workspace.clone();
        let notifier = self.inner.notifier.clone();
        loop {
            if self.inner.stopped.load(Ordering::SeqCst) {
                return;
            }
            if crate::features::enabled(&workspace, "automation.lookout") && crate::lookout::due(&workspace, Utc::now())
            {
                let _ = crate::lookout::check(&workspace, notifier.as_ref()).await;
            }
            if crate::features::enabled(&workspace, "automation.tags") {
                let _ = crate::tags::poll(&workspace, notifier.as_ref()).await;
            }
            // A plain sleep: the wake signal wakes one waiter, and it belongs to the scheduler.
            tokio::time::sleep(COMPANION_PASS).await;
        }
    }

    pub fn emit(&self, event: Event) {
        if self.inner.stopped.load(Ordering::SeqCst) {
            return;
        }
        let Ok(routines) = list(&self.inner.workspace) else { return };
        for routine in routines.into_iter().filter(|r| r.enabled && r.trigger.matches(&event)) {
            self.launch(routine, format!("event {}", event.source), Some(event.clone()));
        }
    }

    pub fn run_now(&self, id: &str) -> anyhow::Result<()> {
        let routine = super::get(&self.inner.workspace, id)?;
        anyhow::ensure!(
            self.launch(routine, "run by the user".into(), None),
            "this routine is already running or ran too often in the last hour"
        );
        Ok(())
    }

    fn launch(&self, routine: Routine, cause: String, event: Option<Event>) -> bool {
        {
            let mut running = self.inner.running.lock().unwrap_or_else(|e| e.into_inner());
            if running.contains(&routine.id) {
                return false;
            }
            let mut rate = self.inner.rate.lock().unwrap_or_else(|e| e.into_inner());
            if !super::allowed_rate(rate.entry(routine.id.clone()).or_default()) {
                return false;
            }
            running.insert(routine.id.clone());
        }
        let inner = self.inner.clone();
        tokio::spawn(async move {
            let id = routine.id.clone();
            let task = tokio::spawn({
                let inner = inner.clone();
                async move { execute(&inner.workspace, &routine, &cause, event.as_ref(), inner.notifier.as_ref()).await }
            });
            let _ = task.await;
            inner.running.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
        });
        true
    }

    fn sync_watcher(&self) {
        use notify::{RecursiveMode, Watcher};
        let wants = list(&self.inner.workspace)
            .unwrap_or_default()
            .iter()
            .any(|r| r.enabled && matches!(&r.trigger, Trigger::Event { source, .. } if source.starts_with("file.")));
        let mut slot = self.inner.watcher.lock().unwrap_or_else(|e| e.into_inner());
        if !wants {
            *slot = None;
            return;
        }
        if slot.is_some() {
            return;
        }
        let runtime = Arc::downgrade(&self.inner);
        let root = self.inner.workspace.clone();
        let handle = tokio::runtime::Handle::current();
        let last: Arc<Mutex<HashMap<PathBuf, Instant>>> = Arc::new(Mutex::new(HashMap::new()));
        let watcher = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
            let Ok(event) = result else { return };
            let source = match event.kind {
                notify::EventKind::Create(_) => "file.created",
                notify::EventKind::Modify(_) => "file.changed",
                _ => return,
            };
            let Some(inner) = runtime.upgrade() else { return };
            for path in event.paths {
                let Ok(relative) = path.strip_prefix(&root) else { continue };
                let first = relative
                    .components()
                    .next()
                    .map(|c| c.as_os_str().to_string_lossy().to_string())
                    .unwrap_or_default();
                if matches!(first.as_str(), ".cascade" | ".git" | "target" | "node_modules")
                    || crate::security::guard::sensitive_path(relative).is_some()
                {
                    continue;
                }
                {
                    let mut seen = last.lock().unwrap_or_else(|e| e.into_inner());
                    if seen.get(&path).is_some_and(|t| t.elapsed() < FILE_DEBOUNCE) {
                        continue;
                    }
                    if seen.len() > 4096 {
                        seen.clear();
                    }
                    seen.insert(path.clone(), Instant::now());
                }
                let subject = relative.to_string_lossy().replace('\\', "/");
                let runtime = Runtime { inner: inner.clone() };
                handle.spawn(async move { runtime.emit(Event::new(source, &subject, serde_json::Value::Null)) });
            }
        });
        if let Ok(mut watcher) = watcher
            && watcher.watch(&self.inner.workspace, RecursiveMode::Recursive).is_ok()
        {
            *slot = Some(watcher);
        }
    }
}
