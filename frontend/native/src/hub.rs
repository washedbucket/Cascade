//! The Model hub and Library pages.
//!
//! - `discover`: searches huggingface.co for GGUF text generation models (`model::hub::search`), lists a
//!   repository's `.gguf` files and downloads one with `model::install_watched`, showing the percentage. Pressing
//!   Search, a result or a file first allows `huggingface.co` and `hf.co` in the network policy.
//! - `library`: the models on this device with Use (switches the chat model) and two tap Delete. Only files inside
//!   Cascade's own models folder are deleted.
//!
//! Network work runs on its own thread with its own Tokio runtime. It hands one `Done` value back through a static
//! mutex, and `poll` (called from the app's update loop) applies it and redraws while a download percentage changes.

use super::*;
use cascade_cli::model::{self, ModelInfo, hub};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

enum Done {
    Models(Vec<hub::HubModel>),
    Files(String, Vec<hub::HubFile>),
    Note(String),
}

static DONE: Mutex<Option<Done>> = Mutex::new(None);
static PERCENT: AtomicU64 = AtomicU64::new(u64::MAX);

#[derive(Default)]
pub struct Panel {
    query: String,
    found: Vec<hub::HubModel>,
    repo: Option<(String, Vec<hub::HubFile>)>,
    local: Vec<ModelInfo>,
    confirm: Option<String>,
    working: bool,
    percent: u64,
    note: String,
}

fn background<F>(work: F)
where
    F: std::future::Future<Output = anyhow::Result<Done>> + Send + 'static,
{
    std::thread::spawn(move || {
        let out = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(anyhow::Error::from)
            .and_then(|r| r.block_on(work));
        let done = out.unwrap_or_else(|e| Done::Note(format!("{e:#}")));
        *DONE.lock().unwrap_or_else(|e| e.into_inner()) = Some(done);
    });
}

fn size(bytes: u64) -> String {
    if bytes >= 1 << 30 {
        format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
    } else {
        format!("{} MB", bytes >> 20)
    }
}

pub fn poll(s: &mut State) -> bool {
    let done = DONE.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(done) = done else {
        let now = PERCENT.load(Ordering::Relaxed);
        return std::mem::replace(&mut s.hub.percent, now) != now;
    };
    s.hub.working = false;
    PERCENT.store(u64::MAX, Ordering::Relaxed);
    match done {
        Done::Models(found) => {
            s.hub.note = if found.is_empty() { "No models found".into() } else { String::new() };
            s.hub.found = found;
        }
        Done::Files(repo, files) => {
            s.hub.note = if files.is_empty() { "No GGUF file in this repository".into() } else { String::new() };
            s.hub.repo = Some((repo, files));
        }
        Done::Note(note) => s.hub.note = note,
    }
    s.hub.refresh(&s.workspace);
    true
}

impl Panel {
    pub fn refresh(&mut self, workspace: &std::path::Path) {
        self.confirm = None;
        self.local = model::local(workspace);
    }

    fn online(&mut self, workspace: &std::path::Path, note: &str) -> bool {
        if self.working {
            return false;
        }
        if let Err(e) = super::allow(workspace, &["huggingface.co", "hf.co"]) {
            self.note = e;
            return false;
        }
        self.working = true;
        self.note = note.into();
        true
    }

    fn search(&mut self, workspace: &std::path::Path) {
        if !self.online(workspace, "Searching…") {
            return;
        }
        self.repo = None;
        let (workspace, query) = (workspace.to_path_buf(), self.query.trim().to_string());
        background(async move {
            Ok(Done::Models(hub::search(&workspace, &query, "text-generation", "gguf", "downloads").await?))
        });
    }

    fn files(&mut self, workspace: &std::path::Path, repo: String) {
        if !self.online(workspace, "Listing files…") {
            return;
        }
        let workspace = workspace.to_path_buf();
        background(async move {
            let files =
                hub::files(&workspace, &repo).await?.into_iter().filter(|f| f.name.ends_with(".gguf")).collect();
            Ok(Done::Files(repo, files))
        });
    }

    fn download(&mut self, workspace: &std::path::Path, repo: String, file: String) {
        if !self.online(workspace, "Downloading…") {
            return;
        }
        let workspace = workspace.to_path_buf();
        background(async move {
            let url = hub::download_url(&repo, &file)?;
            let progress: model::Progress = std::sync::Arc::new(|done: u64, total: Option<u64>| {
                if let Some(total) = total.filter(|t| *t > 0) {
                    PERCENT.store(done.saturating_mul(100) / total, Ordering::Relaxed);
                }
            });
            let watch = model::Watch { progress: Some(progress), cancel: None };
            let name = file.rsplit('/').next().unwrap_or(&file);
            model::install_watched(&workspace, url.as_str(), Some(name), None, &watch).await?;
            Ok(Done::Note(format!("{name} installed")))
        });
    }

    fn delete(&mut self, workspace: &std::path::Path, found: &ModelInfo) {
        if self.confirm.as_deref() != Some(&found.id) {
            self.confirm = Some(found.id.clone());
            return;
        }
        self.note = if found.path.starts_with(cascade_cli::model::adapter::models_dir(workspace)) {
            std::fs::remove_file(&found.path).map_or_else(|e| e.to_string(), |()| format!("Deleted {}", found.id))
        } else {
            "This model lives outside Cascade; delete it where it is".into()
        };
        self.refresh(workspace);
    }
}

fn row(key: &str, title: String, detail: String) -> Div<State> {
    div()
        .key(key)
        .column()
        .gap(3.0)
        .padding(Edges::xy(12.0, 10.0))
        .radius(10.0)
        .background(Color::hex(SIDE))
        .child(t(title, 14.0, TEXT, W::Book))
        .child(t(detail, 12.0, TEXT3, W::Regular))
}

fn page(title: &str, lede: &str, s: &State) -> Div<State> {
    let mut body = div().column().gap(8.0).width(Length::Fraction(1.0)).max_width(760.0).child(page_head(title, lede));
    let percent = PERCENT.load(Ordering::Relaxed);
    let note = if percent == u64::MAX { s.hub.note.clone() } else { format!("Downloading {percent}%") };
    if !note.is_empty() {
        body = body.child(t(note, 13.0, TEXT2, W::Regular));
    }
    body
}

fn frame(key: &str, body: Div<State>) -> Div<State> {
    div()
        .column()
        .align_items(Align::Center)
        .grow()
        .padding(edges(20.0, 16.0, 40.0, 16.0))
        .key(key)
        .scroll()
        .child(body.no_shrink())
}

pub fn discover(s: &State) -> Div<State> {
    let p = &s.hub;
    let look = InputLook {
        background: Some(Color::hex(COMPOSER)),
        text: Color::hex(TEXT),
        placeholder: Color::hex(TEXT3),
        border: Some(Color::hex(LINE)),
        focus: None,
        radius: 10.0,
    };
    let mut body = page("Model hub", "Find GGUF models on huggingface.co and download them to this device.", s)
        .child(
            div().row().child(
                input("hub:query", &p.query, |s: &mut State, v| s.hub.query = v)
                    .placeholder("Search models")
                    .look(look)
                    .text_size(14.0)
                    .grow()
                    .height(Length::Px(40.0))
                    .on_submit(|s: &mut State, v| {
                        s.hub.query = v;
                        s.hub.search(&s.workspace);
                    }),
            ),
        )
        .child(
            div()
                .row()
                .gap(8.0)
                .child(
                    button("hub:search", "Search huggingface.co", true)
                        .on_click(|s: &mut State| s.hub.search(&s.workspace)),
                )
                .child(
                    button("hub:library", "On this device", false)
                        .on_click(|s: &mut State| s.go(Page::Elsewhere("Library"))),
                ),
        );
    if let Some((repo, files)) = &p.repo {
        body = body
            .child(
                div()
                    .row()
                    .child(button("hub:back", "Back to results", false).on_click(|s: &mut State| s.hub.repo = None)),
            )
            .child(t(repo.clone(), 16.0, TEXT, W::Semi));
        for f in files.iter().take(60) {
            let (repo, name) = (repo.clone(), f.name.clone());
            body = body.child(
                row(
                    &format!("hub:file:{}", f.name),
                    f.name.clone(),
                    f.bytes.map_or_else(
                        || "size unknown · tap to download".into(),
                        |b| format!("{} · tap to download", size(b)),
                    ),
                )
                .pointer()
                .hover_background(Color::hex(HOVER))
                .on_click(move |s: &mut State| s.hub.download(&s.workspace, repo.clone(), name.clone())),
            );
        }
    } else {
        for m in p.found.iter().take(40) {
            let id = m.id.clone();
            let fit = if m.compatible == Some(false) { " · not supported by the engine" } else { "" };
            body = body.child(
                row(&format!("hub:model:{}", m.id), m.id.clone(), format!("{} downloads{fit}", m.downloads))
                    .pointer()
                    .hover_background(Color::hex(HOVER))
                    .on_click(move |s: &mut State| s.hub.files(&s.workspace, id.clone())),
            );
        }
    }
    frame("hub:page", body)
}

pub fn library(s: &State) -> Div<State> {
    let p = &s.hub;
    let mut body = page("Library", "Models on this device.", s).child(div().row().child(
        button("lib:hub", "Get more models", true).on_click(|s: &mut State| s.go(Page::Elsewhere("Model hub"))),
    ));
    if p.local.is_empty() {
        body = body.child(t("Nothing downloaded yet.", 13.0, TEXT3, W::Regular));
    }
    for found in &p.local {
        let reference = format!("local:{}", found.id);
        let active = if s.model == reference { " · in use" } else { "" };
        let (used, gone) = (reference.clone(), found.clone());
        let actions = div()
            .row()
            .gap(8.0)
            .margin(edges(6.0, 0.0, 0.0, 0.0))
            .child(
                button(&format!("lib:use:{}", found.id), "Use", false)
                    .on_click(move |s: &mut State| s.model = used.clone()),
            )
            .child(
                button(
                    &format!("lib:del:{}", found.id),
                    if p.confirm.as_deref() == Some(&found.id) { "Tap again to delete" } else { "Delete" },
                    false,
                )
                .on_click(move |s: &mut State| s.hub.delete(&s.workspace, &gone)),
            );
        body = body.child(
            row(&format!("lib:model:{}", found.id), found.id.clone(), format!("{}{active}", size(found.bytes)))
                .child(actions),
        );
    }
    frame("lib:page", body)
}
