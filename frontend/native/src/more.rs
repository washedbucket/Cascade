//! The Search, Routines, More (memory), Train and Lookout pages.
//!
//! - Search: allows DuckDuckGo, Brave and Wikipedia, then searches with `cascade_cli::network::search`. Tapping a
//!   result puts it in the chat box.
//! - Routines: saves a daily prompt routine for the local model, with Run now, Turn on or off and two tap Delete.
//!   `due` runs from the app's update loop every 30 seconds and executes what fell due since the last look, so
//!   routines fire only while the app is open.
//! - More: memory facts (`cascade_cli::memory`), add and two tap forget.
//! - Train: trains a LoRA adapter for the current local model from a `.txt`, `.md` or `.jsonl` file in Files into
//!   `<workspace>/.cascade/adapters`, showing step and loss, with Stop.
//! - Lookout: the inbox of `cascade_cli::lookout` with Check now, and Approve, Done and Dismiss on each open item.

use super::*;
use cascade_cli::{lookout, memory, network, routines, train};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

enum Done {
    Hits(Vec<(String, String, String)>),
    Note(String),
}

static DONE: Mutex<Option<Done>> = Mutex::new(None);
static PROGRESS: Mutex<String> = Mutex::new(String::new());
static CANCEL: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub struct Panel {
    query: String,
    hits: Vec<(String, String, String)>,
    name: String,
    time: String,
    task: String,
    fact: String,
    confirm: Option<String>,
    working: bool,
    pub note: String,
    progress: String,
    routines: Vec<routines::Routine>,
    facts: Vec<(String, String)>,
    inbox: Vec<lookout::Item>,
    data: Vec<std::path::PathBuf>,
    checked: Option<(Instant, chrono::DateTime<chrono::Utc>)>,
}

fn background<F>(work: F)
where
    F: FnOnce() -> anyhow::Result<Done> + Send + 'static,
{
    std::thread::spawn(move || {
        let done = work().unwrap_or_else(|e| Done::Note(format!("{e:#}")));
        *DONE.lock().unwrap_or_else(|e| e.into_inner()) = Some(done);
    });
}

fn block<T>(future: impl std::future::Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(future)
}

fn due(s: &mut State) {
    if s.more.checked.is_some_and(|(at, _)| at.elapsed().as_secs() < 30) {
        return;
    }
    let now = chrono::Utc::now();
    let since = s.more.checked.map_or(now, |(_, at)| at);
    s.more.checked = Some((Instant::now(), now));
    let Ok(all) = routines::list(&s.workspace) else { return };
    let Some((at, ids)) = routines::next_due(&all, since) else { return };
    if at > now {
        return;
    }
    let workspace = s.workspace.clone();
    std::thread::spawn(move || {
        for routine in all.iter().filter(|r| ids.contains(&r.id)) {
            let _ = block(routines::execute(&workspace, routine, "schedule", None, None));
        }
    });
}

pub fn poll(s: &mut State) -> bool {
    due(s);
    let progress = PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let moved = progress != s.more.progress;
    s.more.progress = progress;
    let Some(done) = DONE.lock().unwrap_or_else(|e| e.into_inner()).take() else { return moved };
    s.more.working = false;
    match done {
        Done::Hits(hits) => {
            s.more.note = if hits.is_empty() { "No results".into() } else { String::new() };
            s.more.hits = hits;
        }
        Done::Note(note) => s.more.note = note,
    }
    s.more.refresh(&s.workspace);
    true
}

impl Panel {
    pub fn refresh(&mut self, workspace: &Path) {
        self.confirm = None;
        self.routines = routines::list(workspace).unwrap_or_default();
        self.inbox = lookout::inbox(workspace).unwrap_or_default();
        self.facts = memory::load(workspace)
            .map(|store| store.items.into_iter().map(|m| (m.id, m.text)).collect())
            .unwrap_or_default();
        self.data = std::fs::read_dir(super::code::imports(workspace))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| ["txt", "md", "jsonl"].iter().any(|k| e.eq_ignore_ascii_case(k))))
            .collect();
    }

    fn search(&mut self, workspace: &Path) {
        let query = self.query.trim().to_string();
        if query.is_empty() || self.working {
            return;
        }
        if let Err(e) = super::allow(workspace, &["duckduckgo.com", "search.brave.com", "wikipedia.org"]) {
            self.note = e;
            return;
        }
        let policy = match network::load(workspace) {
            Ok(policy) => policy,
            Err(e) => {
                self.note = format!("{e:#}");
                return;
            }
        };
        self.working = true;
        self.note = "Searching…".into();
        background(move || {
            let report = block(network::search::search(&policy, &query, 2, 20))?;
            Ok(Done::Hits(report.results.into_iter().map(|r| (r.title, r.url, r.snippet)).collect()))
        });
    }

    fn add_routine(&mut self, workspace: &Path, model: &str) {
        let (name, time, task) =
            (self.name.trim().to_string(), self.time.trim().to_string(), self.task.trim().to_string());
        if task.is_empty() {
            self.note = "Say what the routine should do".into();
            return;
        }
        let model = model.starts_with("local:").then(|| model.to_string());
        let draft = routines::Draft {
            name,
            description: String::new(),
            trigger: routines::Trigger::At { time, days: Vec::new() },
            steps: vec![routines::Step::Prompt { text: task, model }],
            mode: cascade_cli::config::PermissionMode::Manual,
        };
        match routines::create(workspace, draft, None, true) {
            Ok(_) => {
                self.name.clear();
                self.task.clear();
                self.note = "Routine saved".into();
            }
            Err(e) => self.note = format!("{e:#}"),
        }
        self.refresh(workspace);
    }

    fn check(&mut self, workspace: &Path) {
        if self.working {
            return;
        }
        self.working = true;
        self.note = "Checking…".into();
        let workspace = workspace.to_path_buf();
        background(move || {
            let found = block(lookout::check(&workspace, None))?;
            Ok(Done::Note(format!("{} new", found.len())))
        });
    }

    fn approve(&mut self, workspace: &Path, id: String) {
        if self.working {
            return;
        }
        self.working = true;
        self.note = "Running…".into();
        let workspace = workspace.to_path_buf();
        background(move || {
            let item = block(lookout::approve(&workspace, &id, None))?;
            Ok(Done::Note(item.result.unwrap_or_else(|| "Sent for approval".into())))
        });
    }

    fn close(&mut self, workspace: &Path, id: &str, done: bool) {
        if let Err(e) = lookout::dismiss(workspace, id, done) {
            self.note = format!("{e:#}");
        }
        self.refresh(workspace);
    }

    fn run_now(&mut self, workspace: &Path, id: String) {
        if self.working {
            return;
        }
        self.working = true;
        self.note = "Running…".into();
        let workspace = workspace.to_path_buf();
        background(move || {
            let routine = routines::get(&workspace, &id)?;
            let run = block(routines::execute(&workspace, &routine, "manual", None, None))?;
            let summary: Vec<String> = run.steps.into_iter().map(|step| step.summary).collect();
            Ok(Done::Note(format!("{}: {}", if run.ok { "Done" } else { "Failed" }, summary.join(" · "))))
        });
    }

    fn train(&mut self, workspace: &Path, model: &str, data: std::path::PathBuf) {
        if self.working {
            return;
        }
        let Some(base) = model
            .strip_prefix("local:")
            .and_then(|id| cascade_cli::model::local(workspace).into_iter().find(|m| m.id == id))
        else {
            self.note = "Pick a local model in Library first".into();
            return;
        };
        let folder = workspace.join(".cascade").join("adapters");
        if let Err(e) = std::fs::create_dir_all(&folder) {
            self.note = e.to_string();
            return;
        }
        let stem = data.file_stem().map_or_else(|| "adapter".into(), |n| n.to_string_lossy().into_owned());
        let output = folder.join(format!("{stem}.gguf"));
        self.working = true;
        self.note = "Training…".into();
        CANCEL.store(false, Ordering::Relaxed);
        background(move || {
            let job: train::LoraJob =
                serde_json::from_value(serde_json::json!({ "model": base.path, "data": data, "output": output }))?;
            let result = train::lora(&job, &CANCEL, &mut |p| {
                *PROGRESS.lock().unwrap_or_else(|e| e.into_inner()) =
                    format!("Step {} of {} · loss {:.3}", p.step, p.total, p.loss);
            });
            PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).clear();
            Ok(Done::Note(format!("Adapter saved: {}", result?.display())))
        });
    }
}

fn look() -> InputLook {
    InputLook {
        background: Some(Color::hex(COMPOSER)),
        text: Color::hex(TEXT),
        placeholder: Color::hex(TEXT3),
        border: Some(Color::hex(LINE)),
        focus: None,
        radius: 10.0,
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

fn page(title: &str, lede: &str, p: &Panel) -> Div<State> {
    let mut body = div().column().gap(8.0).width(Length::Fraction(1.0)).max_width(760.0).child(page_head(title, lede));
    let note = if p.progress.is_empty() { &p.note } else { &p.progress };
    if !note.is_empty() {
        body = body.child(t(note.clone(), 13.0, TEXT2, W::Regular));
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

pub fn search_page(s: &State) -> Div<State> {
    let p = &s.more;
    let mut body = page(
        "Search",
        "Web search without an account. Searching allows DuckDuckGo, Brave and Wikipedia, and sends them your words.",
        p,
    )
    .child(
        div().row().child(
            input("search:query", &p.query, |s: &mut State, v| s.more.query = v)
                .placeholder("Search the web")
                .look(look())
                .text_size(14.0)
                .grow()
                .height(Length::Px(40.0))
                .on_submit(|s: &mut State, v| {
                    s.more.query = v;
                    s.more.search(&s.workspace);
                }),
        ),
    )
    .child(
        div().row().child(button("search:go", "Search", true).on_click(|s: &mut State| s.more.search(&s.workspace))),
    );
    for (i, (title, url, snippet)) in p.hits.iter().enumerate() {
        let ask = format!("{title}\n{url}\n{snippet}");
        body = body.child(
            row(&format!("search:{i}"), title.clone(), format!("{url}\n{snippet}"))
                .pointer()
                .hover_background(Color::hex(HOVER))
                .on_click(move |s: &mut State| {
                    s.draft = ask.clone();
                    s.go(Page::Chat);
                }),
        );
    }
    frame("search:page", body)
}

pub fn lookout_page(s: &State) -> Div<State> {
    let p = &s.more;
    let mut body = page("Lookout", "What needs your attention in the sources you chose to watch.", p).child(
        div().row().child(button("lk:check", "Check now", true).on_click(|s: &mut State| s.more.check(&s.workspace))),
    );
    for item in p.inbox.iter().filter(|i| !matches!(i.state, lookout::State::Done | lookout::State::Dismissed)) {
        let (run, done, gone) = (item.id.clone(), item.id.clone(), item.id.clone());
        let mut actions = div().row().gap(8.0).margin(edges(6.0, 0.0, 0.0, 0.0));
        if item.action.is_some() {
            actions = actions.child(
                button(&format!("lk:ok:{}", item.id), "Approve", true)
                    .on_click(move |s: &mut State| s.more.approve(&s.workspace, run.clone())),
            );
        }
        actions = actions
            .child(
                button(&format!("lk:done:{}", item.id), "Done", false)
                    .on_click(move |s: &mut State| s.more.close(&s.workspace, &done, true)),
            )
            .child(
                button(&format!("lk:no:{}", item.id), "Dismiss", false)
                    .on_click(move |s: &mut State| s.more.close(&s.workspace, &gone, false)),
            );
        body = body.child(row(&format!("lk:{}", item.id), item.title.clone(), item.why.clone()).child(actions));
    }
    frame("lookout:page", body)
}

pub fn routines_page(s: &State) -> Div<State> {
    let p = &s.more;
    let field = |key: &str, value: &str, hint: &str, set: fn(&mut State, String)| {
        input(key, value, set).placeholder(hint).look(look()).text_size(14.0).grow().height(Length::Px(40.0))
    };
    let mut body = page("Routines", "Daily tasks for the local model. They fire while Cascade is open.", p)
        .child(div().row().child(field("rt:name", &p.name, "Name", |s, v| s.more.name = v)))
        .child(div().row().child(field("rt:time", &p.time, "Time, like 08:30", |s, v| s.more.time = v)))
        .child(div().row().child(field("rt:task", &p.task, "What should it do?", |s, v| s.more.task = v)))
        .child(div().row().child(button("rt:add", "Save routine", true).on_click(|s: &mut State| {
            let model = s.model.clone();
            s.more.add_routine(&s.workspace, &model);
        })));
    for r in &p.routines {
        let (run, toggle, gone, enabled) = (r.id.clone(), r.id.clone(), r.id.clone(), r.enabled);
        let actions = div()
            .row()
            .gap(8.0)
            .margin(edges(6.0, 0.0, 0.0, 0.0))
            .child(
                button(&format!("rt:run:{}", r.id), "Run now", false)
                    .on_click(move |s: &mut State| s.more.run_now(&s.workspace, run.clone())),
            )
            .child(button(&format!("rt:on:{}", r.id), if r.enabled { "Turn off" } else { "Turn on" }, false).on_click(
                move |s: &mut State| {
                    if let Err(e) = routines::set_enabled(&s.workspace, &toggle, !enabled) {
                        s.more.note = format!("{e:#}");
                    }
                    s.more.refresh(&s.workspace);
                },
            ))
            .child(
                button(
                    &format!("rt:del:{}", r.id),
                    if p.confirm.as_deref() == Some(&r.id) { "Tap again to delete" } else { "Delete" },
                    false,
                )
                .on_click(move |s: &mut State| {
                    if s.more.confirm.as_deref() != Some(&gone) {
                        s.more.confirm = Some(gone.clone());
                        return;
                    }
                    if let Err(e) = routines::delete(&s.workspace, &gone) {
                        s.more.note = format!("{e:#}");
                    }
                    s.more.refresh(&s.workspace);
                }),
            );
        let state = if r.enabled { "on" } else { "off" };
        body = body.child(
            row(&format!("rt:{}", r.id), r.name.clone(), format!("{} · {state}", routines::describe(&r.trigger)))
                .child(actions),
        );
    }
    frame("rt:page", body)
}

pub fn memory_page(s: &State) -> Div<State> {
    let p = &s.more;
    let mut body =
        page("More", "Memory: facts Cascade keeps on this device and recalls in chats. Tap one twice to forget it.", p)
            .child(
                div()
                    .row()
                    .gap(8.0)
                    .child(
                        input("mem:fact", &p.fact, |s: &mut State, v| s.more.fact = v)
                            .placeholder("Something to remember")
                            .look(look())
                            .text_size(14.0)
                            .grow()
                            .height(Length::Px(40.0)),
                    )
                    .child(button("mem:add", "Add", true).on_click(|s: &mut State| {
                        match memory::add(&s.workspace, None, s.more.fact.trim(), "manual", None) {
                            Ok(_) => s.more.fact.clear(),
                            Err(e) => s.more.note = format!("{e:#}"),
                        }
                        s.more.refresh(&s.workspace);
                    })),
            );
    for (id, text) in &p.facts {
        let gone = id.clone();
        let detail = if p.confirm.as_deref() == Some(id) { "Tap again to forget" } else { "" };
        body = body.child(
            row(&format!("mem:{id}"), text.clone(), detail.into())
                .pointer()
                .hover_background(Color::hex(HOVER))
                .on_click(move |s: &mut State| {
                    if s.more.confirm.as_deref() != Some(&gone) {
                        s.more.confirm = Some(gone.clone());
                        return;
                    }
                    if let Err(e) = memory::remove(&s.workspace, &gone) {
                        s.more.note = format!("{e:#}");
                    }
                    s.more.refresh(&s.workspace);
                }),
        );
    }
    frame("mem:page", body)
}

pub fn train_page(s: &State) -> Div<State> {
    let p = &s.more;
    let mut body = page(
        "Train",
        "Train a small LoRA adapter for the current local model from a text file in Files. Slow on a phone.",
        p,
    );
    if p.working {
        body = body.child(div().row().child(
            button("train:stop", "Stop", false).on_click(|_: &mut State| CANCEL.store(true, Ordering::Relaxed)),
        ));
    }
    if p.data.is_empty() {
        body = body.child(t("Import a .txt, .md or .jsonl file on the Code page first.", 13.0, TEXT3, W::Regular));
    }
    for (i, path) in p.data.iter().enumerate() {
        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let data = path.clone();
        body = body.child(
            row(&format!("train:{i}"), name, "tap to train on this file".into())
                .pointer()
                .hover_background(Color::hex(HOVER))
                .on_click(move |s: &mut State| {
                    let model = s.model.clone();
                    s.more.train(&s.workspace, &model, data.clone());
                }),
        );
    }
    frame("train:page", body)
}
