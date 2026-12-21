//! Discover, Notebooks, Mods, Helpers and Code graph, drawn like the web interface's pages of the same names.
//!
//! - Discover: news by topic through Cascade's private search (`se`), nothing fetched until Load stories.
//! - Notebooks: the notebooks and how many sources each holds, with New notebook.
//! - Mods: the installed mods with Turn on or off and Remove.
//! - Helpers: agents started for a task (`cascade_cli::herd`): Start, Stop, Remove and their latest report.
//! - Code graph: the project's code graph state and a question search over its symbols.
//!
//! - Finance: market indices, coins and rates, and a quote for any symbol (`cascade_cli::explore`).
//! - Health: topics and studies for a search, from public health sources.
//! - Sandboxes (and MiniS): the containers and images of `cascade_cli::containers`, with Stop.
//!
//! - Flows: saved flows with their nodes and trigger, and the latest runs, with Delete.
//! - Model Arena: one prompt sent to two local or cloud models, timed side by side.
//! - Export: a trained model folder written as GGUF (f16, q8_0, q4_0) or safetensors.
//!
//! - Extensions: skills, plugins, connectors and MCP servers, each with its on/off switch, Refresh and Remove.
//! - Portfolio: holdings with cost and live price, and price alerts (`cascade_cli::portfolio`).
//! - API: the local gateway, started and stopped here, with its keys and recent traffic.
//!
//! - Images: pictures made on this computer with the native engine (`cascade_cli::imagegen`), saved to the gallery under the session `native-images` and shown below the prompt.
//!
//! - Audio: speech (Orpheus) and music (MusicGen) made on this computer, saved to the gallery under the session `native-audio`; the finished clip's file is named below the prompt.
//!
//! - Data Recipes: documents turned into a training set (JSONL) as plain text passages or as question-and-answer pairs a model writes; the same method as the web interface.
//!
//! - Cascade Studio: the Studio apps (photo, video, audio, 3D, design and office), each opened in Cascade Studio's own window; the program is found as the web interface finds it (`CASCADE_STUDIO`, beside Cascade, or on the path).
//!
//! - 3D: models made from a text description (`cascade_cli::meshes`) by the chosen provider, listed with their state, exported as `.glb` into the workspace's `exports` folder, and removed.
//!
//! - Cascade Search: safe search, AI overview, history, the ad, tracker and malware blocker with its lists, hidden sites, and the remembered searches (`se` settings).
//!
//! - Browser (and Web): an address field that opens the page in the system browser; http and https only.
//! - Terminal: runs a command in the workspace folder and shows its output.
//!
//! Work that waits on the network or a disk scan runs on a thread; `poll` applies its result to the state.

use super::*;
use cascade_cli::audiogen::{self, musicgen, nn, orpheus, snac};
use cascade_cli::explore::{self, Vertical};
use cascade_cli::meshes;
use cascade_cli::{
    codegraph, connectors, containers, extensions, features, flow, gallery, gateway, herd, imagegen, model, mods,
    notebooks, portfolio, se, skills,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Apply = Box<dyn FnOnce(&mut State) + Send>;

static DONE: Mutex<Option<Apply>> = Mutex::new(None);

const TOPICS: &[(&str, &str)] = &[
    ("Top stories", "top news today"),
    ("World", "world news"),
    ("Technology", "technology news"),
    ("Science", "science news"),
    ("Business", "business and markets news"),
    ("Health", "health news"),
    ("Sports", "sports news"),
    ("Culture", "arts and culture news"),
];

#[derive(Default)]
pub struct Panel {
    topic: usize,
    custom: String,
    stories: Option<Vec<(String, String, String)>>,
    notebooks: Vec<(String, usize)>,
    new_notebook: String,
    mods: Vec<(String, String, String, bool)>,
    helpers: Vec<(String, String, String, String)>,
    agent: String,
    task: String,
    graph: String,
    question: String,
    hits: Vec<(String, String, String)>,
    symbol: String,
    market: Vec<(String, String)>,
    health_query: String,
    health: Vec<(String, String, String)>,
    boxes: Vec<(String, String, String, String)>,
    images: usize,
    flows: Vec<(String, String)>,
    runs: Vec<String>,
    local: Vec<String>,
    arena_prompt: String,
    arena: [String; 2],
    answers: [Option<(f32, f32, String)>; 2],
    export_model: String,
    export_output: String,
    export_format: u8,
    skills: Vec<(String, String, bool, bool)>,
    plugins: Vec<(String, String, bool, bool)>,
    connectors: Vec<(String, String, String, bool, Vec<String>)>,
    servers: Vec<(String, String, usize)>,
    holdings: Vec<(String, String, f64, f64)>,
    alerts: Vec<(String, String, String)>,
    prices: HashMap<String, f64>,
    hold_symbol: String,
    hold_quantity: String,
    hold_cost: String,
    alert_symbol: String,
    alert_above: String,
    gate_keys: Vec<(String, String, bool)>,
    gate_label: String,
    gate_secret: String,
    gate_traffic: Vec<String>,
    pictures: Vec<(String, String, String)>,
    picture: usize,
    image_prompt: String,
    image_negative: String,
    made: Option<std::rc::Rc<nrl::pixmap::Pixmap>>,
    made_note: String,
    sounds: Vec<(String, String, &'static str, String)>,
    sound: usize,
    sound_text: String,
    sound_voice: String,
    sound_seconds: String,
    sound_made: String,
    recipe_files: String,
    recipe_output: String,
    recipe_qa: bool,
    recipe_model: usize,
    recipe_pairs: String,
    meshes: Vec<(String, String, String, String)>,
    mesh_provider: usize,
    mesh_prompt: String,
    se: Option<se::Settings>,
    lists: Vec<(String, String, bool, bool)>,
    history: Vec<String>,
    site: String,
    address: String,
    command: String,
    output: String,
    working: bool,
    note: String,
}

fn spawn(s: &mut State, note: &str, work: impl FnOnce() -> Apply + Send + 'static) {
    if s.extra.working {
        return;
    }
    s.extra.working = true;
    s.extra.note = note.to_string();
    std::thread::spawn(move || {
        let apply = work();
        *DONE.lock().unwrap_or_else(|e| e.into_inner()) = Some(apply);
    });
}

fn block<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("runtime").block_on(future)
}

pub fn poll(s: &mut State) -> bool {
    let Some(apply) = DONE.lock().unwrap_or_else(|e| e.into_inner()).take() else { return false };
    s.extra.working = false;
    s.extra.note.clear();
    apply(s);
    true
}

pub fn refresh(s: &mut State) {
    let ws = s.workspace.clone();
    let p = &mut s.extra;
    p.note.clear();
    p.notebooks = notebooks::list(&ws).into_iter().map(|n| (n.title, n.sources.len())).collect();
    let catalog = mods::catalog(&ws);
    p.mods = catalog
        .mods
        .into_iter()
        .map(|m| (m.manifest.meta.id, m.manifest.meta.name, m.manifest.meta.description, m.enabled))
        .collect();
    p.helpers = herd::list(&ws).into_iter().map(|h| (h.id, h.agent, h.task, h.status)).collect();
    if p.agent.is_empty() {
        p.agent = "cascade".into();
    }
    p.flows = flow::list(&ws)
        .into_iter()
        .map(|(name, loaded)| match loaded {
            Ok(f) => (
                name,
                format!(
                    "{} · {} nodes · {}",
                    f.description,
                    f.nodes.len(),
                    format!("{:?}", f.trigger.kind).to_lowercase()
                ),
            ),
            Err(e) => (name, format!("invalid: {e:#}")),
        })
        .collect();
    p.runs = flow::runs(&ws, 10)
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            format!(
                "{} · {} · {:.1}s · {}",
                r.started_at.format("%Y-%m-%d %H:%M"),
                r.flow,
                r.seconds,
                if r.ok { "ok" } else { "failed" }
            )
        })
        .collect();
    p.local = model::adapter::local_models(&ws).into_iter().map(|m| m.id).collect();
    for slot in 0..2 {
        if p.arena[slot].is_empty() {
            p.arena[slot] = p.local.get(slot).or(p.local.first()).cloned().unwrap_or_default();
        }
    }
    p.recipe_model = p.recipe_model.min(p.local.len().saturating_sub(1));
    if p.recipe_pairs.is_empty() {
        p.recipe_pairs = "4".into();
    }
    if p.recipe_output.is_empty() {
        p.recipe_output = ws.join("recipe.jsonl").display().to_string();
    }
    if p.export_model.is_empty() {
        p.export_model = ws.join("models").display().to_string();
    }
    let listed = skills::catalog(&ws);
    p.skills = listed
        .skills
        .into_iter()
        .map(|k| {
            let on = k.builtin || features::enabled(&ws, &format!("skill.{}", k.name));
            (k.name, k.description, on, k.builtin)
        })
        .collect();
    let plugins = extensions::catalog(&ws);
    p.plugins = plugins
        .plugins
        .into_iter()
        .map(|k| {
            let on = k.builtin || features::enabled(&ws, &format!("plugin.{}", k.name));
            (k.name, k.description, on, k.builtin)
        })
        .collect();
    p.connectors = connectors::status(&ws)
        .unwrap_or_default()
        .into_iter()
        .map(|c| {
            (
                c.manifest.id,
                c.manifest.name,
                c.manifest.description,
                c.enabled,
                c.manifest.abilities.into_iter().map(|a| a.id).collect(),
            )
        })
        .collect();
    p.servers = connectors::mcp::servers(&ws).into_iter().map(|x| (x.id, x.name, x.tools.len())).collect();
    if let Ok(book) = portfolio::book(&ws) {
        p.holdings = book.holdings.into_iter().map(|h| (h.id, h.symbol, h.quantity, h.cost)).collect();
        p.alerts = book
            .alerts
            .into_iter()
            .map(|a| {
                (
                    a.id,
                    a.symbol,
                    format!(
                        "{}{}",
                        a.above.map(|v| format!("above {v}")).unwrap_or_default(),
                        a.below.map(|v| format!("below {v}")).unwrap_or_default()
                    ),
                )
            })
            .collect();
    }
    p.gate_keys = gateway::keys(&ws).unwrap_or_default().into_iter().map(|k| (k.id, k.label, k.revoked)).collect();
    p.gate_traffic = GATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|(g, _)| {
            g.traffic()
                .into_iter()
                .rev()
                .take(10)
                .map(|t| format!("{} {} {} · {} · {} ms", t.status, t.method, t.path, t.model, t.millis))
                .collect()
        })
        .unwrap_or_default();
    p.pictures = imagegen::catalog::models(&cascade_cli::model::folders::files(&ws))
        .into_iter()
        .map(|m| (m.id, m.label, m.missing.join(", ")))
        .collect();
    p.picture = p.picture.min(p.pictures.len().saturating_sub(1));
    p.sounds = audiogen::models(&cascade_cli::model::folders::files(&ws))
        .into_iter()
        .filter(|m| m.kind == "speech" || m.kind == "music")
        .map(|m| (m.id, m.label, m.kind, m.missing.join(", ")))
        .collect();
    p.sound = p.sound.min(p.sounds.len().saturating_sub(1));
    if p.sound_voice.is_empty() {
        p.sound_voice = "tara".into();
    }
    if p.sound_seconds.is_empty() {
        p.sound_seconds = "10".into();
    }
    p.meshes = meshes::list(&ws, "native-3d")
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let state = match m.status {
                meshes::Status::Running => format!("{} {}%", m.stage, m.progress),
                meshes::Status::Ready => format!("ready · {} KB", m.bytes / 1024),
                meshes::Status::Failed => m.error.unwrap_or_else(|| "failed".into()),
            };
            (m.id, m.title, m.prompt, state)
        })
        .collect();
    p.se = Some(se::settings(&ws));
    p.lists = se::lists::status(&ws)
        .into_iter()
        .map(|l| (l.id.to_string(), l.name.to_string(), l.enabled, l.bundled))
        .collect();
    p.history = se::history::list(&ws, 100).unwrap_or_default().into_iter().map(|h| h.query).collect();
    p.graph = match codegraph::status(&ws) {
        Ok(f) => format!("{} files, {} symbols", f.files, f.symbols),
        Err(e) => format!("{e:#}"),
    };
}

fn field(key: &str, value: &str, hint: &str, set: fn(&mut State, String)) -> Div<State> {
    div().row().child(
        input(key, value, set)
            .placeholder(hint)
            .look(InputLook {
                background: Some(Color::hex(COMPOSER)),
                text: Color::hex(TEXT),
                placeholder: Color::hex(TEXT3),
                border: Some(Color::hex(LINE)),
                focus: None,
                radius: 10.0,
            })
            .text_size(14.0)
            .grow()
            .height(Length::Px(40.0)),
    )
}

fn card(key: &str, title: String, detail: String) -> Div<State> {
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

fn hint(text: &str) -> Div<State> {
    div().child(t(text.to_string(), 13.0, TEXT3, W::Regular))
}

fn frame(key: &str, title: &str, lede: &str, p: &Panel, body: Vec<Div<State>>) -> Div<State> {
    let mut column =
        div().column().gap(8.0).width(Length::Fraction(1.0)).max_width(760.0).child(page_head(title, lede));
    if !p.note.is_empty() {
        column = column.child(t(p.note.clone(), 13.0, TEXT2, W::Regular));
    }
    for part in body {
        column = column.child(part);
    }
    div()
        .column()
        .align_items(Align::Center)
        .grow()
        .padding(edges(20.0, 16.0, 40.0, 16.0))
        .key(key)
        .scroll()
        .child(column.no_shrink())
}

fn cut(text: &str, n: usize) -> String {
    if text.chars().count() > n {
        format!("{}…", text.chars().take(n - 1).collect::<String>())
    } else {
        text.to_string()
    }
}

pub fn discover_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut topics = div().row().gap(6.0);
    for (i, (name, _)) in TOPICS.iter().enumerate() {
        topics = topics.child(button(&format!("dc:t:{i}"), name, p.topic == i && p.custom.trim().is_empty()).on_click(
            move |s: &mut State| {
                s.extra.topic = i;
                s.extra.custom.clear();
            },
        ));
    }
    let mut body = vec![
        topics,
        field("dc:custom", &p.custom, "Any topic", |s, v| s.extra.custom = v),
        div().row().child(button("dc:load", "Load stories", true).on_click(|s: &mut State| {
            let ws = s.workspace.clone();
            let text = if s.extra.custom.trim().is_empty() {
                TOPICS[s.extra.topic].1.to_string()
            } else {
                s.extra.custom.trim().to_string()
            };
            spawn(s, "Loading…", move || {
                let query = se::Query { text, category: se::Category::News, from_agent: false, fresh: false };
                let result = block(se::search(&ws, &query));
                Box::new(move |s: &mut State| match result {
                    Ok(r) => {
                        s.extra.stories = Some(
                            r.items.into_iter().map(|i| (i.title, i.source.unwrap_or_default(), i.snippet)).collect(),
                        )
                    }
                    Err(e) => s.extra.note = format!("{e:#}"),
                })
            });
        })),
    ];
    match &p.stories {
        None => body.push(hint("Pick a topic and choose Load stories.")),
        Some(list) if list.is_empty() => body.push(hint("No stories found.")),
        Some(list) => {
            for (i, (title, source, snippet)) in list.iter().enumerate() {
                let ask = format!("{title}\n{snippet}");
                body.push(
                    card(&format!("dc:{i}"), title.clone(), format!("{source}\n{}", cut(snippet, 240)))
                        .pointer()
                        .hover_background(Color::hex(HOVER))
                        .on_click(move |s: &mut State| {
                            s.draft = ask.clone();
                            s.go(Page::Chat);
                        }),
                );
            }
        }
    }
    frame(
        "discover:page",
        "Discover",
        "News and stories, found through Cascade's private search. Nothing is fetched until you ask, and every request follows your network rules.",
        p,
        body,
    )
}

pub fn notebooks_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = vec![
        field("nb:new", &p.new_notebook, "Notebook title", |s, v| s.extra.new_notebook = v),
        div().row().child(button("nb:add", "New notebook", true).on_click(|s: &mut State| {
            let title = s.extra.new_notebook.trim().to_string();
            if title.is_empty() {
                return;
            }
            match notebooks::create(&s.workspace, &title) {
                Ok(_) => s.extra.new_notebook.clear(),
                Err(e) => s.extra.note = format!("{e:#}"),
            }
            refresh(s);
        })),
    ];
    if p.notebooks.is_empty() {
        body.push(hint("No notebooks yet."));
    }
    for (i, (title, sources)) in p.notebooks.iter().enumerate() {
        body.push(card(
            &format!("nb:{i}"),
            title.clone(),
            format!("{sources} source{}", if *sources == 1 { "" } else { "s" }),
        ));
    }
    frame("notebooks:page", "Notebooks", "Collect sources and notes, then ask questions about them.", p, body)
}

pub fn mods_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = Vec::new();
    if p.mods.is_empty() {
        body.push(hint("No mods are installed."));
    }
    for (i, (id, name, about, on)) in p.mods.iter().enumerate() {
        let (toggle, gone) = (id.clone(), id.clone());
        let on = *on;
        let actions = div()
            .row()
            .gap(8.0)
            .margin(edges(6.0, 0.0, 0.0, 0.0))
            .child(button(&format!("md:t:{i}"), if on { "Turn off" } else { "Turn on" }, false).on_click(
                move |s: &mut State| {
                    if let Err(e) = mods::set_enabled(&s.workspace, &toggle, !on) {
                        s.extra.note = format!("{e:#}");
                    }
                    refresh(s);
                },
            ))
            .child(button(&format!("md:x:{i}"), "Remove", false).on_click(move |s: &mut State| {
                if let Err(e) = mods::remove(&s.workspace, &gone) {
                    s.extra.note = format!("{e:#}");
                }
                refresh(s);
            }));
        body.push(
            card(
                &format!("md:{i}"),
                if name.is_empty() { id.clone() } else { name.clone() },
                format!("{about}\n{}", if on { "on" } else { "off" }),
            )
            .child(actions),
        );
    }
    frame("mods:page", "Mods", "Changes to Cascade's engine and look that you install, turn on and remove.", p, body)
}

pub fn helpers_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut agents = div().row().gap(8.0);
    for name in herd::AGENTS {
        agents = agents.child(
            button(&format!("hd:a:{name}"), name, p.agent == *name)
                .on_click(move |s: &mut State| s.extra.agent = name.to_string()),
        );
    }
    let mut body = vec![
        agents,
        field("hd:task", &p.task, "What should the helper do?", |s, v| s.extra.task = v),
        div().row().child(button("hd:start", "Start helper", true).on_click(|s: &mut State| {
            let (ws, agent, task) = (s.workspace.clone(), s.extra.agent.clone(), s.extra.task.trim().to_string());
            if task.is_empty() {
                return;
            }
            spawn(s, "Starting…", move || {
                let started = herd::start(&ws, &agent, &task, None);
                if let Ok(h) = &started {
                    let (ws, id) = (ws.clone(), h.id.clone());
                    std::thread::spawn(move || block(herd::drive(ws, id)));
                }
                Box::new(move |s: &mut State| {
                    match started {
                        Ok(_) => s.extra.task.clear(),
                        Err(e) => s.extra.note = format!("{e:#}"),
                    }
                    refresh(s);
                })
            });
        })),
    ];
    if p.helpers.is_empty() {
        body.push(hint("No helpers yet. Start one with a task."));
    }
    for (i, (id, agent, task, status)) in p.helpers.iter().enumerate() {
        let (stop, gone) = (id.clone(), id.clone());
        let last =
            herd::reports(&s.workspace, id).ok().and_then(|r| r.last().map(|r| cut(&r.text, 240))).unwrap_or_default();
        let actions = div()
            .row()
            .gap(8.0)
            .margin(edges(6.0, 0.0, 0.0, 0.0))
            .child(button(&format!("hd:s:{i}"), "Stop", false).on_click(move |s: &mut State| {
                if let Err(e) = herd::stop(&s.workspace, &stop) {
                    s.extra.note = format!("{e:#}");
                }
                refresh(s);
            }))
            .child(button(&format!("hd:x:{i}"), "Remove", false).on_click(move |s: &mut State| {
                if let Err(e) = herd::remove(&s.workspace, &gone) {
                    s.extra.note = format!("{e:#}");
                }
                refresh(s);
            }));
        body.push(
            card(
                &format!("hd:{i}"),
                cut(task.lines().next().unwrap_or(""), 90),
                format!("{id} · {agent} · {status}\n{last}"),
            )
            .child(actions),
        );
    }
    frame(
        "helpers:page",
        "Helpers",
        "Agents that work on a task while you do something else, and report back.",
        p,
        body,
    )
}

pub fn graph_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = vec![
        hint(&p.graph),
        div()
            .row()
            .gap(8.0)
            .child(button("cg:scan", "Scan project", false).on_click(|s: &mut State| {
                let ws = s.workspace.clone();
                spawn(s, "Scanning…", move || {
                    let done =
                        codegraph::refresh(&ws).map(|(_, f)| format!("{} files, {} symbols", f.files, f.symbols));
                    Box::new(move |s: &mut State| match done {
                        Ok(text) => s.extra.graph = text,
                        Err(e) => s.extra.note = format!("{e:#}"),
                    })
                });
            }))
            .child(button("cg:clear", "Clear graph", false).on_click(|s: &mut State| {
                if let Err(e) = codegraph::clear(&s.workspace) {
                    s.extra.note = format!("{e:#}");
                }
                refresh(s);
            })),
        field("cg:q", &p.question, "Where is it, who calls it, what does it do?", |s, v| s.extra.question = v),
        div().row().child(button("cg:find", "Find", true).on_click(|s: &mut State| {
            let (ws, question) = (s.workspace.clone(), s.extra.question.trim().to_string());
            if question.is_empty() {
                return;
            }
            spawn(s, "Searching…", move || {
                let found = codegraph::find(&ws, &question, 20);
                Box::new(move |s: &mut State| match found {
                    Ok(hits) => {
                        s.extra.hits = hits
                            .into_iter()
                            .map(|h| {
                                (
                                    format!("{} {}", h.node.kind, h.node.qualified),
                                    format!("{}:{}", h.node.path, h.node.line),
                                    h.node.signature,
                                )
                            })
                            .collect()
                    }
                    Err(e) => s.extra.note = format!("{e:#}"),
                })
            });
        })),
    ];
    for (i, (title, place, signature)) in p.hits.iter().enumerate() {
        body.push(card(&format!("cg:{i}"), title.clone(), format!("{place}\n{signature}")));
    }
    frame(
        "graph:page",
        "Code graph",
        "A map of the project's symbols and who calls whom, built on this computer.",
        p,
        body,
    )
}

fn price(value: f64) -> String {
    format!("{value:.2}")
}

fn gated(s: &mut State, vertical: Vertical) -> bool {
    match super::allow(&s.workspace, vertical.hosts()) {
        Ok(()) => true,
        Err(e) => {
            s.extra.note = e;
            false
        }
    }
}

pub fn finance_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = vec![
        div().row().gap(8.0).child(button("fn:load", "Load markets", true).on_click(|s: &mut State| {
            if !gated(s, Vertical::Finance) {
                return;
            }
            let ws = s.workspace.clone();
            spawn(s, "Loading…", move || {
                let result = block(explore::markets(&ws, "USD"));
                Box::new(move |s: &mut State| match result {
                    Ok(m) => {
                        let mut lines = Vec::new();
                        for q in m.indices {
                            lines.push((q.name, format!("{} {} ({:+.2}%)", price(q.price), q.currency, q.percent)));
                        }
                        for c in m.coins {
                            lines.push((c.name, format!("{} USD ({:+.2}%)", price(c.price), c.percent)));
                        }
                        for (code, rate) in m.rates {
                            lines.push((format!("USD to {code}"), price(rate)));
                        }
                        s.extra.market = lines;
                        if !m.errors.is_empty() {
                            s.extra.note = m.errors.join("\n");
                        }
                    }
                    Err(e) => s.extra.note = format!("{e:#}"),
                })
            });
        })),
        field("fn:sym", &p.symbol, "Symbol, like AAPL or BTC-USD", |s, v| s.extra.symbol = v),
        div().row().child(button("fn:quote", "Get quote", false).on_click(|s: &mut State| {
            let symbol = s.extra.symbol.trim().to_string();
            if symbol.is_empty() || !gated(s, Vertical::Finance) {
                return;
            }
            let ws = s.workspace.clone();
            spawn(s, "Loading…", move || {
                let result = block(explore::quote(&ws, &symbol, "1d"));
                Box::new(move |s: &mut State| match result {
                    Ok(q) => s.extra.market.insert(
                        0,
                        (
                            format!("{} {}", q.symbol, q.name),
                            format!(
                                "{} {} ({:+.2}%) · day {}–{}",
                                price(q.price),
                                q.currency,
                                q.percent,
                                q.day_low.map_or("-".into(), price),
                                q.day_high.map_or("-".into(), price)
                            ),
                        ),
                    ),
                    Err(e) => s.extra.note = format!("{e:#}"),
                })
            });
        })),
    ];
    if p.market.is_empty() {
        body.push(hint("Choose Load markets, or look up a symbol."));
    }
    for (i, (name, line)) in p.market.iter().enumerate() {
        body.push(card(&format!("fn:{i}"), name.clone(), line.clone()));
    }
    frame(
        "finance:page",
        "Finance",
        "Markets, coins and exchange rates. Only the symbols you look up are sent.",
        p,
        body,
    )
}

pub fn health_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body =
        vec![
            field("hl:q", &p.health_query, "A condition, medicine or question", |s, v| s.extra.health_query = v),
            div().row().child(button("hl:go", "Search", true).on_click(|s: &mut State| {
                let query = s.extra.health_query.trim().to_string();
                if query.is_empty() || !gated(s, Vertical::Health) {
                    return;
                }
                let ws = s.workspace.clone();
                spawn(s, "Searching…", move || {
                    let result = block(explore::health(&ws, &query));
                    Box::new(move |s: &mut State| match result {
                        Ok(h) => {
                            let mut rows: Vec<(String, String, String)> = h
                                .topics
                                .into_iter()
                                .map(|t| (t.title, format!("{}\n{}", t.source, cut(&t.summary, 280)), t.url))
                                .collect();
                            rows.extend(h.studies.into_iter().map(|x| {
                                (x.title, format!("{} · {} {}\n{}", x.authors, x.journal, x.year, x.url), x.url)
                            }));
                            s.extra.health = rows;
                            if !h.errors.is_empty() {
                                s.extra.note = h.errors.join("\n");
                            }
                        }
                        Err(e) => s.extra.note = format!("{e:#}"),
                    })
                });
            })),
        ];
    for (i, (title, detail, _)) in p.health.iter().enumerate() {
        let ask = format!(
            "Explain this in plain words, as general health information and not medical advice: {title}\n{detail}"
        );
        body.push(
            card(&format!("hl:{i}"), title.clone(), detail.clone())
                .pointer()
                .hover_background(Color::hex(HOVER))
                .on_click(move |s: &mut State| {
                    s.draft = ask.clone();
                    s.go(Page::Chat);
                }),
        );
    }
    frame(
        "health:page",
        "Health",
        "Public health information. Only your search words are sent; this is not medical advice.",
        p,
        body,
    )
}

pub fn load_sandboxes(s: &mut State) {
    spawn(s, "Loading…", || {
        let overview = block(containers::overview());
        Box::new(move |s: &mut State| {
            let minis = &overview["minis"];
            s.extra.boxes = minis["containers"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| {
                    let text = |k: &str| c[k].as_str().unwrap_or("").to_string();
                    (text("id"), text("name"), text("image"), text("status"))
                })
                .collect();
            s.extra.images = minis["images"].as_array().map_or(0, Vec::len);
            if let Some(e) = overview["error"].as_str() {
                s.extra.note = e.to_string();
            }
        })
    });
}

pub fn sandboxes_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = vec![
        div().row().child(button("sx:refresh", "Refresh", false).on_click(load_sandboxes)),
        hint(&format!(
            "{} container{} · {} image{}",
            p.boxes.len(),
            if p.boxes.len() == 1 { "" } else { "s" },
            p.images,
            if p.images == 1 { "" } else { "s" }
        )),
    ];
    for (i, (id, name, image, status)) in p.boxes.iter().enumerate() {
        let stop = id.clone();
        let actions = div().row().margin(edges(6.0, 0.0, 0.0, 0.0)).child(
            button(&format!("sx:s:{i}"), "Stop", false).on_click(move |s: &mut State| {
                if let Err(e) = containers::stop(&stop) {
                    s.extra.note = format!("{e:#}");
                }
                load_sandboxes(s);
            }),
        );
        body.push(card(&format!("sx:{i}"), name.clone(), format!("{image} · {status}")).child(actions));
    }
    frame("sandboxes:page", "Sandboxes", "Containers and images that run on this computer.", p, body)
}

pub fn flows_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = Vec::new();
    if p.flows.is_empty() {
        body.push(hint("No flows yet. Ask Cascade in chat to build one."));
    }
    for (i, (name, detail)) in p.flows.iter().enumerate() {
        let gone = name.clone();
        let actions = div().row().margin(edges(6.0, 0.0, 0.0, 0.0)).child(
            button(&format!("fl:x:{i}"), "Delete", false).on_click(move |s: &mut State| {
                if let Err(e) = flow::remove(&s.workspace, &gone) {
                    s.extra.note = format!("{e:#}");
                }
                refresh(s);
            }),
        );
        body.push(card(&format!("fl:{i}"), name.clone(), detail.clone()).child(actions));
    }
    if !p.runs.is_empty() {
        body.push(hint("Recent runs"));
        for (i, line) in p.runs.iter().enumerate() {
            body.push(card(&format!("fl:r:{i}"), line.clone(), String::new()));
        }
    }
    frame("flows:page", "Flows", "Steps that run on their own or when you ask, saved on this computer.", p, body)
}

fn pick(key: &str, p: &Panel, slot: usize) -> Div<State> {
    let mut row = div().column().gap(6.0);
    for (i, id) in p.local.iter().enumerate() {
        let id = id.clone();
        row = row.child(
            button(&format!("{key}:{slot}:{i}"), &id, p.arena[slot] == id)
                .on_click(move |s: &mut State| s.extra.arena[slot] = id.clone()),
        );
    }
    row
}

pub fn arena_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = vec![field("ar:p", &p.arena_prompt, "One prompt for both models", |s, v| s.extra.arena_prompt = v)];
    if p.local.is_empty() {
        body.push(hint("No local models yet. Add one from Model hub."));
    }
    body.push(pick("ar:m", p, 0));
    body.push(pick("ar:m", p, 1));
    body.push(div().row().child(button("ar:go", "Ask both", true).on_click(|s: &mut State| {
        let prompt = s.extra.arena_prompt.trim().to_string();
        if prompt.is_empty() {
            return;
        }
        let (ws, models) = (s.workspace.clone(), s.extra.arena.clone());
        s.extra.answers = [None, None];
        spawn(s, "Asking…", move || {
            let ask = |m: &str| {
                let start = std::time::Instant::now();
                let text = block(model::adapter::complete(&ws, m, "", &prompt)).unwrap_or_else(|e| format!("{e:#}"));
                let seconds = start.elapsed().as_secs_f32();
                (seconds, text.split_whitespace().count() as f32 / seconds.max(0.001), text)
            };
            let answers = [Some(ask(&models[0])), Some(ask(&models[1]))];
            Box::new(move |s: &mut State| s.extra.answers = answers)
        });
    })));
    for slot in 0..2 {
        if let Some((seconds, wps, text)) = &p.answers[slot] {
            body.push(card(
                &format!("ar:a:{slot}"),
                p.arena[slot].clone(),
                format!("{seconds:.1}s · {wps:.1} words/s\n{text}"),
            ));
        }
    }
    frame("arena:page", "Model Arena", "Send one prompt to two models and compare the answers and the speed.", p, body)
}

pub fn export_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let formats = ["gguf-f16", "gguf-q8_0", "gguf-q4_0", "safetensors"];
    let mut row = div().column().gap(6.0);
    for (i, name) in formats.iter().enumerate() {
        row = row.child(
            button(&format!("ex:f:{i}"), name, p.export_format as usize == i)
                .on_click(move |s: &mut State| s.extra.export_format = i as u8),
        );
    }
    let body = vec![
        field("ex:m", &p.export_model, "Model folder", |s, v| s.extra.export_model = v),
        field("ex:o", &p.export_output, "Output file or folder", |s, v| s.extra.export_output = v),
        row,
        div().row().child(button("ex:go", "Export", true).on_click(|s: &mut State| {
            let (model_dir, out) = (s.extra.export_model.trim().to_string(), s.extra.export_output.trim().to_string());
            let format =
                ["gguf-f16", "gguf-q8_0", "gguf-q4_0", "safetensors"][s.extra.export_format as usize].to_string();
            if model_dir.is_empty() || out.is_empty() {
                s.extra.note = "Give the model folder and where to write it.".into();
                return;
            }
            spawn(s, "Exporting…", move || {
                let done = cascade_cli::train::agent::export(
                    std::path::Path::new(&model_dir),
                    std::path::Path::new(&out),
                    &format,
                );
                Box::new(move |s: &mut State| {
                    s.extra.note = match done {
                        Ok(path) => format!("Wrote {}", path.display()),
                        Err(e) => format!("{e:#}"),
                    }
                })
            });
        })),
    ];
    frame(
        "export:page",
        "Export",
        "Write a trained model as GGUF or safetensors for llama.cpp, LM Studio, Ollama or vLLM.",
        p,
        body,
    )
}

fn switch(
    key: String,
    title: String,
    detail: String,
    on: bool,
    locked: bool,
    toggle: impl Fn(&mut State, bool) + 'static,
) -> Div<State> {
    let mut row = div().row().margin(edges(6.0, 0.0, 0.0, 0.0));
    if locked {
        row = row.child(hint("Built in"));
    } else {
        row = row.child(button(&format!("{key}:t"), if on { "Turn off" } else { "Turn on" }, false).on_click(
            move |s: &mut State| {
                toggle(s, !on);
                refresh(s);
            },
        ));
    }
    card(&key, title, format!("{detail}\n{}", if on { "on" } else { "off" })).child(row)
}

pub fn extensions_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = vec![hint("Skills")];
    for (i, (name, about, on, builtin)) in p.skills.iter().enumerate() {
        let id = format!("skill.{name}");
        body.push(switch(format!("sk:{i}"), name.clone(), about.clone(), *on, *builtin, move |s, v| {
            if let Err(e) = features::set(&s.workspace, &id, v) {
                s.extra.note = format!("{e:#}");
            }
        }));
    }
    body.push(hint("Plugins"));
    for (i, (name, about, on, builtin)) in p.plugins.iter().enumerate() {
        let id = format!("plugin.{name}");
        body.push(switch(format!("pl:{i}"), name.clone(), about.clone(), *on, *builtin, move |s, v| {
            if let Err(e) = features::set(&s.workspace, &id, v) {
                s.extra.note = format!("{e:#}");
            }
        }));
    }
    body.push(hint("Connectors"));
    for (i, (id, name, about, on, abilities)) in p.connectors.iter().enumerate() {
        let (id, abilities) = (id.clone(), abilities.clone());
        body.push(switch(format!("cn:{i}"), name.clone(), about.clone(), *on, false, move |s, v| {
            let done = if v {
                connectors::enable(&s.workspace, &id, &abilities).map(|_| ())
            } else {
                connectors::disable(&s.workspace, &id).map(|_| ())
            };
            if let Err(e) = done {
                s.extra.note = format!("{e:#}");
            }
        }));
    }
    body.push(hint("MCP servers"));
    if p.servers.is_empty() {
        body.push(hint("No MCP servers added."));
    }
    for (i, (id, name, tools)) in p.servers.iter().enumerate() {
        let (look, gone) = (id.clone(), id.clone());
        let actions = div()
            .row()
            .gap(8.0)
            .margin(edges(6.0, 0.0, 0.0, 0.0))
            .child(button(&format!("mc:r:{i}"), "Refresh", false).on_click(move |s: &mut State| {
                let (ws, id) = (s.workspace.clone(), look.clone());
                spawn(s, "Refreshing…", move || {
                    let done = block(connectors::mcp::refresh(&ws, &id));
                    Box::new(move |s: &mut State| {
                        if let Err(e) = done {
                            s.extra.note = format!("{e:#}");
                        }
                        refresh(s);
                    })
                });
            }))
            .child(button(&format!("mc:x:{i}"), "Remove", false).on_click(move |s: &mut State| {
                if let Err(e) = connectors::mcp::remove(&s.workspace, &gone) {
                    s.extra.note = format!("{e:#}");
                }
                refresh(s);
            }));
        body.push(card(&format!("mc:{i}"), name.clone(), format!("{tools} tools")).child(actions));
    }
    frame(
        "extensions:page",
        "Extensions",
        "Skills, plugins, connectors and MCP servers that add to what Cascade can do.",
        p,
        body,
    )
}

static GATE: Mutex<Option<(Arc<gateway::Gateway>, tokio::sync::oneshot::Sender<()>)>> = Mutex::new(None);

pub fn portfolio_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = vec![
        field("pf:sym", &p.hold_symbol, "Symbol", |s, v| s.extra.hold_symbol = v),
        field("pf:qty", &p.hold_quantity, "Quantity", |s, v| s.extra.hold_quantity = v),
        field("pf:cost", &p.hold_cost, "Cost per unit", |s, v| s.extra.hold_cost = v),
        div()
            .row()
            .gap(8.0)
            .child(button("pf:add", "Add holding", true).on_click(|s: &mut State| {
                let p = &s.extra;
                let (Ok(quantity), Ok(cost)) =
                    (p.hold_quantity.trim().parse::<f64>(), p.hold_cost.trim().parse::<f64>())
                else {
                    s.extra.note = "Quantity and cost must be numbers.".into();
                    return;
                };
                let holding = portfolio::Holding {
                    id: String::new(),
                    symbol: p.hold_symbol.trim().to_uppercase(),
                    quantity,
                    cost,
                    note: String::new(),
                    added: chrono::Utc::now(),
                };
                match portfolio::save_holding(&s.workspace, holding) {
                    Ok(_) => {
                        s.extra.hold_symbol.clear();
                        s.extra.hold_quantity.clear();
                        s.extra.hold_cost.clear();
                    }
                    Err(e) => s.extra.note = format!("{e:#}"),
                }
                refresh(s);
            }))
            .child(button("pf:prices", "Load prices", false).on_click(|s: &mut State| {
                if !gated(s, Vertical::Finance) {
                    return;
                }
                let (ws, symbols) =
                    (s.workspace.clone(), s.extra.holdings.iter().map(|h| h.1.clone()).collect::<Vec<_>>());
                spawn(s, "Loading…", move || {
                    let prices: HashMap<String, f64> = symbols
                        .into_iter()
                        .filter_map(|sym| block(explore::quote(&ws, &sym, "1d")).ok().map(|q| (sym, q.price)))
                        .collect();
                    Box::new(move |s: &mut State| s.extra.prices = prices)
                });
            })),
    ];
    if p.holdings.is_empty() {
        body.push(hint("No holdings yet."));
    }
    let mut worth = 0.0;
    let mut spent = 0.0;
    for (i, (id, symbol, quantity, cost)) in p.holdings.iter().enumerate() {
        let gone = id.clone();
        let now = p.prices.get(symbol).copied();
        spent += quantity * cost;
        worth += quantity * now.unwrap_or(*cost);
        let detail = match now {
            Some(price) => format!("{quantity} at {cost} · now {price:.2} · {:+.2}", (price - cost) * quantity),
            None => format!("{quantity} at {cost}"),
        };
        let actions = div().row().margin(edges(6.0, 0.0, 0.0, 0.0)).child(
            button(&format!("pf:x:{i}"), "Remove", false).on_click(move |s: &mut State| {
                if let Err(e) = portfolio::remove_holding(&s.workspace, &gone) {
                    s.extra.note = format!("{e:#}");
                }
                refresh(s);
            }),
        );
        body.push(card(&format!("pf:{i}"), symbol.clone(), detail).child(actions));
    }
    if !p.holdings.is_empty() {
        body.push(hint(&format!("Cost {spent:.2} · value {worth:.2} · {:+.2}", worth - spent)));
    }
    body.push(hint("Alerts"));
    body.push(field("pf:asym", &p.alert_symbol, "Symbol", |s, v| s.extra.alert_symbol = v));
    body.push(field("pf:aabove", &p.alert_above, "Alert when the price goes above", |s, v| s.extra.alert_above = v));
    body.push(div().row().child(button("pf:aadd", "Add alert", false).on_click(|s: &mut State| {
        let Ok(above) = s.extra.alert_above.trim().parse::<f64>() else {
            s.extra.note = "The price must be a number.".into();
            return;
        };
        let alert = portfolio::Alert {
            id: String::new(),
            symbol: s.extra.alert_symbol.trim().to_uppercase(),
            above: Some(above),
            below: None,
            created: chrono::Utc::now(),
            fired: None,
        };
        match portfolio::save_alert(&s.workspace, alert) {
            Ok(_) => {
                s.extra.alert_symbol.clear();
                s.extra.alert_above.clear();
            }
            Err(e) => s.extra.note = format!("{e:#}"),
        }
        refresh(s);
    })));
    for (i, (id, symbol, rule)) in p.alerts.iter().enumerate() {
        let gone = id.clone();
        let actions = div().row().margin(edges(6.0, 0.0, 0.0, 0.0)).child(
            button(&format!("pf:ax:{i}"), "Remove", false).on_click(move |s: &mut State| {
                if let Err(e) = portfolio::remove_alert(&s.workspace, &gone) {
                    s.extra.note = format!("{e:#}");
                }
                refresh(s);
            }),
        );
        body.push(card(&format!("pf:a:{i}"), symbol.clone(), rule.clone()).child(actions));
    }
    frame(
        "portfolio:page",
        "Portfolio",
        "Your holdings and price alerts, kept on this computer. Prices are looked up only when you ask.",
        p,
        body,
    )
}

fn gate_running() -> bool {
    GATE.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

pub fn api_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let running = gate_running();
    let mut body = vec![
        hint(&if running {
            format!("Gateway running on port {}", gateway::DEFAULT_PORT)
        } else {
            "Gateway stopped".to_string()
        }),
        div().row().child(if running {
            button("ap:stop", "Stop gateway", false).on_click(|s: &mut State| {
                if let Some((_, stop)) = GATE.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    let _ = stop.send(());
                }
                refresh(s);
            })
        } else {
            button("ap:start", "Start gateway", true).on_click(|s: &mut State| {
                let ws = s.workspace.clone();
                if let Err(e) =
                    features::require(&ws, "gateway").and_then(|_| gateway::check_port(gateway::DEFAULT_PORT))
                {
                    s.extra.note = format!("{e:#}");
                    return;
                }
                let server = gateway::Gateway::new(&ws, gateway::DEFAULT_PORT, None);
                let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
                let running = server.clone();
                std::thread::spawn(move || {
                    let _ = block(gateway::serve(running, async move {
                        let _ = stopped.await;
                    }));
                });
                *GATE.lock().unwrap_or_else(|e| e.into_inner()) = Some((server, stop));
                refresh(s);
            })
        }),
        hint("Keys"),
        field("ap:label", &p.gate_label, "Key name", |s, v| s.extra.gate_label = v),
        div().row().child(button("ap:new", "Create key", false).on_click(|s: &mut State| {
            let label = s.extra.gate_label.trim().to_string();
            if label.is_empty() {
                return;
            }
            match gateway::create_key(&s.workspace, &label, gateway::Scopes::default(), gateway::Limits::default()) {
                Ok((_, secret)) => {
                    s.extra.gate_secret = secret;
                    s.extra.gate_label.clear();
                }
                Err(e) => s.extra.note = format!("{e:#}"),
            }
            refresh(s);
        })),
    ];
    if !p.gate_secret.is_empty() {
        body.push(card("ap:secret", "New key, shown once".into(), p.gate_secret.clone()));
    }
    for (i, (id, label, revoked)) in p.gate_keys.iter().enumerate() {
        let gone = id.clone();
        let mut actions = div().row().margin(edges(6.0, 0.0, 0.0, 0.0));
        if !revoked {
            actions = actions.child(button(&format!("ap:r:{i}"), "Revoke", false).on_click(move |s: &mut State| {
                if let Err(e) = gateway::revoke(&s.workspace, &gone) {
                    s.extra.note = format!("{e:#}");
                }
                refresh(s);
            }));
        }
        body.push(
            card(&format!("ap:k:{i}"), label.clone(), if *revoked { "revoked".into() } else { "active".into() })
                .child(actions),
        );
    }
    if !p.gate_traffic.is_empty() {
        body.push(hint("Recent requests"));
        for (i, line) in p.gate_traffic.iter().enumerate() {
            body.push(card(&format!("ap:t:{i}"), line.clone(), String::new()));
        }
    }
    frame(
        "api:page",
        "API",
        "Let other apps use your local models through an OpenAI-style address on this computer.",
        p,
        body,
    )
}

struct Quiet;

impl imagegen::Watch for Quiet {
    fn stage(&self, _: &str) {}
    fn step(&self, _: usize, _: usize) {}
    fn cancelled(&self) -> bool {
        false
    }
}

pub fn images_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = Vec::new();
    if p.pictures.is_empty() {
        body.push(hint("No picture models yet. Add one from Model hub."));
    }
    for (i, (_, label, missing)) in p.pictures.iter().enumerate() {
        let text = if missing.is_empty() { label.clone() } else { format!("{label} (needs {missing})") };
        body.push(
            button(&format!("im:m:{i}"), &text, p.picture == i).on_click(move |s: &mut State| s.extra.picture = i),
        );
    }
    body.push(field("im:p", &p.image_prompt, "Describe the picture", |s, v| s.extra.image_prompt = v));
    body.push(field("im:n", &p.image_negative, "What to leave out (optional)", |s, v| s.extra.image_negative = v));
    body.push(div().row().child(button("im:go", "Generate", true).on_click(|s: &mut State| {
        let prompt = s.extra.image_prompt.trim().to_string();
        let Some((id, _, missing)) = s.extra.pictures.get(s.extra.picture).cloned() else { return };
        if prompt.is_empty() || !missing.is_empty() {
            s.extra.note = if missing.is_empty() {
                "Describe the picture first.".into()
            } else {
                format!("This model still needs {missing}.")
            };
            return;
        }
        let (ws, negative) = (s.workspace.clone(), s.extra.image_negative.trim().to_string());
        spawn(s, "Generating…", move || {
            let made = (|| -> anyhow::Result<(Vec<u8>, String)> {
                let model = imagegen::catalog::models(&cascade_cli::model::folders::files(&ws))
                    .into_iter()
                    .find(|m| m.id == id)
                    .ok_or_else(|| anyhow::anyhow!("the model is gone"))?;
                let mut options =
                    imagegen::Options { prompt: prompt.clone(), negative, ..imagegen::Options::default() };
                options.seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64 % 4_294_967_291 + 1)
                    .unwrap_or(1);
                let (png, report) = imagegen::generate(&model.files, &options, &Quiet)?;
                let title: String = prompt.chars().take(60).collect();
                let note = format!(
                    "{} · {} steps · seed {} · {:.0} s",
                    report.family.label(),
                    report.steps,
                    report.seed,
                    report.seconds
                );
                gallery::add_image(&ws, "native-images", &title, &format!("{prompt}\n\n{note}"), &png, None)?;
                Ok((png, note))
            })();
            Box::new(move |s: &mut State| match made {
                Ok((png, note)) => {
                    s.extra.made = nrl::pixmap::Pixmap::decode_png(&png).map(std::rc::Rc::new);
                    s.extra.made_note = note;
                }
                Err(e) => s.extra.note = format!("{e:#}"),
            })
        });
    })));
    if let Some(picture) = &p.made {
        let (w, h) = (picture.width as f32, picture.height as f32);
        let scale = (640.0 / w).min(1.0);
        body.push(div().child(nrl::ui::image(picture.clone(), w * scale, h * scale)));
        body.push(hint(&p.made_note));
    }
    frame("images:page", "Images", "Pictures made on this computer. Nothing is sent anywhere.", p, body)
}

struct Silent;

impl imagegen::Watch for Silent {
    fn stage(&self, _: &str) {}
    fn step(&self, _: usize, _: usize) {}
    fn cancelled(&self) -> bool {
        false
    }
}

pub fn audio_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = Vec::new();
    if p.sounds.is_empty() {
        body.push(hint("No speech or music models yet. Add one from Model hub."));
    }
    for (i, (_, label, kind, missing)) in p.sounds.iter().enumerate() {
        let text =
            if missing.is_empty() { format!("{label} ({kind})") } else { format!("{label} ({kind}, needs {missing})") };
        body.push(button(&format!("au:m:{i}"), &text, p.sound == i).on_click(move |s: &mut State| s.extra.sound = i));
    }
    body.push(field("au:t", &p.sound_text, "What to say, or the music to make", |s, v| s.extra.sound_text = v));
    body.push(field("au:v", &p.sound_voice, "Voice (speech only)", |s, v| s.extra.sound_voice = v));
    body.push(field("au:s", &p.sound_seconds, "Seconds (music only)", |s, v| s.extra.sound_seconds = v));
    body.push(div().row().child(button("au:go", "Make", true).on_click(|s: &mut State| {
        let text = s.extra.sound_text.trim().to_string();
        let Some((id, _, kind, missing)) = s.extra.sounds.get(s.extra.sound).cloned() else { return };
        if text.is_empty() || !missing.is_empty() {
            s.extra.note = if missing.is_empty() {
                "Write something first.".into()
            } else {
                format!("This model still needs {missing}.")
            };
            return;
        }
        let (ws, voice, seconds) = (
            s.workspace.clone(),
            s.extra.sound_voice.trim().to_string(),
            s.extra.sound_seconds.trim().parse::<f32>().unwrap_or(10.0).clamp(1.0, 30.0),
        );
        spawn(s, "Making…", move || {
            let made = (|| -> anyhow::Result<String> {
                let model = audiogen::models(&cascade_cli::model::folders::files(&ws))
                    .into_iter()
                    .find(|m| m.id == id)
                    .ok_or_else(|| anyhow::anyhow!("the model is gone"))?;
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(1)
                    | 1;
                let (samples, rate, note) = if kind == "music" {
                    let (samples, rate) = musicgen::compose(
                        &model.model,
                        &text,
                        seconds,
                        3.0,
                        1.0,
                        seed,
                        None,
                        imagegen::vocab::load,
                        &Silent,
                    )?;
                    (samples, rate, format!("MusicGen · {seconds:.0} s · seed {seed}"))
                } else {
                    let codec = snac::Snac::load(model.codec.as_deref().ok_or_else(|| {
                        anyhow::anyhow!("the SNAC codec is missing; download it with the voice pack")
                    })?)?;
                    let request =
                        orpheus::Request { text: &text, voice: &voice, reference: None, temperature: 0.6, seed };
                    let samples = orpheus::speak(&model.model, &codec, &request, &Silent)?;
                    (samples, codec.rate, format!("Orpheus · {voice} · seed {seed}"))
                };
                let title: String = text.chars().take(60).collect();
                let item = gallery::add_clip_bytes(
                    &ws,
                    "native-audio",
                    &nn::wav(&samples, rate),
                    "wav",
                    &title,
                    &format!("{text}\n\n{note}"),
                )?;
                let path = gallery::clip_path(&ws, "native-audio", &item.id)?;
                Ok(format!("{note}\n{}", path.display()))
            })();
            Box::new(move |s: &mut State| match made {
                Ok(text) => s.extra.sound_made = text,
                Err(e) => s.extra.note = format!("{e:#}"),
            })
        });
    })));
    if !p.sound_made.is_empty() {
        body.push(card("au:out", "Saved".into(), p.sound_made.clone()));
    }
    frame("audio:page", "Audio", "Speech and music made on this computer. Nothing is sent anywhere.", p, body)
}

const RECIPE_PROMPT: &str = "Write question-and-answer pairs that teach the content of the passage below. Each question must be answerable from the passage alone; answers must be complete, correct and written in the passage's language. Return only JSON lines, one per pair, each exactly {\"prompt\": \"...\", \"response\": \"...\"}.";

fn make_recipe(
    ws: &std::path::Path,
    files: Vec<String>,
    output: String,
    model_id: Option<String>,
    pairs: usize,
) -> anyhow::Result<(usize, usize)> {
    use std::io::Write;
    let chunk = 3000;
    let mut passages: Vec<(String, String)> = Vec::new();
    for f in &files {
        let doc = cascade_cli::documents::read(std::path::Path::new(f))?;
        let body = doc.text();
        let mut cur = String::new();
        for para in body.split("\n\n") {
            if cur.len() + para.len() > chunk && !cur.is_empty() {
                passages.push((doc.name.clone(), std::mem::take(&mut cur)));
            }
            cur.push_str(para);
            cur.push_str("\n\n");
        }
        if !cur.trim().is_empty() {
            passages.push((doc.name.clone(), cur));
        }
    }
    anyhow::ensure!(!passages.is_empty(), "no text found in those files");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&output)?);
    let mut written = 0;
    for (name, passage) in &passages {
        match &model_id {
            Some(model) => {
                let prompt = format!("{RECIPE_PROMPT}\nWrite {pairs} pairs.\n\nPassage from {name}:\n{passage}");
                let reply = block(model::adapter::complete(ws, model, "", &prompt))?;
                for line in reply.lines() {
                    let line = line.trim().trim_start_matches("```json").trim_start_matches("```").trim();
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(line)
                        && v.get("prompt").and_then(|x| x.as_str()).is_some_and(|x| !x.trim().is_empty())
                        && v.get("response").and_then(|x| x.as_str()).is_some_and(|x| !x.trim().is_empty())
                    {
                        writeln!(out, "{}", serde_json::json!({"prompt": v["prompt"], "response": v["response"]}))?;
                        written += 1;
                    }
                }
            }
            None => {
                writeln!(out, "{}", serde_json::json!({"text": passage.trim()}))?;
                written += 1;
            }
        }
    }
    out.flush()?;
    Ok((passages.len(), written))
}

pub fn recipes_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = vec![
        field("dr:f", &p.recipe_files, "Files, separated by commas", |s, v| s.extra.recipe_files = v),
        field("dr:o", &p.recipe_output, "Write the training set to", |s, v| s.extra.recipe_output = v),
        div()
            .row()
            .gap(8.0)
            .child(button("dr:text", "Plain text", !p.recipe_qa).on_click(|s: &mut State| s.extra.recipe_qa = false))
            .child(
                button("dr:qa", "Question and answer pairs", p.recipe_qa)
                    .on_click(|s: &mut State| s.extra.recipe_qa = true),
            ),
    ];
    if p.recipe_qa {
        body.push(field("dr:n", &p.recipe_pairs, "Pairs per passage", |s, v| s.extra.recipe_pairs = v));
        for (i, id) in p.local.iter().enumerate() {
            body.push(
                button(&format!("dr:m:{i}"), id, p.recipe_model == i)
                    .on_click(move |s: &mut State| s.extra.recipe_model = i),
            );
        }
    }
    body.push(div().row().child(button("dr:go", "Make training set", true).on_click(|s: &mut State| {
        let files: Vec<String> =
            s.extra.recipe_files.split(',').map(|f| f.trim().to_string()).filter(|f| !f.is_empty()).collect();
        let output = s.extra.recipe_output.trim().to_string();
        if files.is_empty() || output.is_empty() {
            s.extra.note = "Give the files and where to write the set.".into();
            return;
        }
        let model = if s.extra.recipe_qa {
            match s.extra.local.get(s.extra.recipe_model) {
                Some(m) => Some(m.clone()),
                None => {
                    s.extra.note = "Question-and-answer recipes need a model to write the pairs.".into();
                    return;
                }
            }
        } else {
            None
        };
        let (ws, pairs) = (s.workspace.clone(), s.extra.recipe_pairs.trim().parse::<usize>().unwrap_or(4).clamp(1, 20));
        spawn(s, "Working…", move || {
            let done = make_recipe(&ws, files, output.clone(), model, pairs);
            Box::new(move |s: &mut State| {
                s.extra.note = match done {
                    Ok((passages, written)) => format!("Wrote {written} rows from {passages} passages to {output}"),
                    Err(e) => format!("{e:#}"),
                }
            })
        });
    })));
    frame("recipes:page", "Data Recipes", "Turn documents into a training set that Train can read.", p, body)
}

const STUDIO: &[(&str, &str, &str, &str)] = &[
    ("Creative", "photo", "Photo", "Layers, retouching and painting"),
    ("Creative", "vector", "Vector", "Paths, shapes and type"),
    ("Creative", "develop", "Develop", "Tone and colour for photos"),
    ("Creative", "video", "Video", "Cutting on the timeline"),
    ("Creative", "motion", "Motion", "Keyframes, effects and titles"),
    ("Creative", "audio", "Audio", "Waveform editing and cleanup"),
    ("Creative", "model", "3D", "Modeling, sculpting and Blender's formats"),
    ("Creative", "design", "Design", "Screens and prototypes, with AI"),
    ("Creative", "layout", "Layout", "Print pages, posters and cards as PDF"),
    ("Office", "docs", "Docs", "Documents; opens and saves Word files"),
    ("Office", "sheets", "Sheets", "Formulas and charts; Excel files"),
    ("Office", "slides", "Slides", "Presentations; PowerPoint files"),
    ("Office", "pdf", "PDF", "Read, merge, split and reorder"),
    ("Office", "notes", "Notes", "Linked notes with backlinks and a graph"),
    ("Office", "library", "Library", "Browse and preview your files"),
];

fn studio_program() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("CASCADE_STUDIO").map(std::path::PathBuf::from).filter(|p| p.is_file()) {
        return Some(path);
    }
    let exe = std::env::current_exe().ok()?;
    let here = exe.parent()?;
    let name = if cfg!(windows) { "cascade-studio.exe" } else { "cascade-studio" };
    [
        here.join(name),
        here.join("..").join("Cascade Studio").join(name),
        here.join("..").join("cascade-studio").join(name),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .or_else(|| cascade_cli::agents::locate("cascade-studio"))
}

pub fn studio_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = Vec::new();
    match studio_program() {
        None => body.push(hint("Cascade Studio is not installed next to Cascade. Install it from the same release, or set CASCADE_STUDIO to its program.")),
        Some(_) => body.push(hint("Each app opens in Cascade Studio's own window and uses the models on this computer for its AI tools.")),
    }
    let mut group = "";
    for (kind, id, name, about) in STUDIO {
        if *kind != group {
            group = kind;
            body.push(hint(kind));
        }
        let id = id.to_string();
        body.push(
            card(&format!("st:{id}"), name.to_string(), about.to_string())
                .pointer()
                .hover_background(Color::hex(HOVER))
                .on_click(move |s: &mut State| match studio_program() {
                    Some(program) => {
                        if let Err(e) = std::process::Command::new(program).args(["--app", &id]).spawn() {
                            s.extra.note = format!("Cascade Studio could not start: {e}");
                        }
                    }
                    None => s.extra.note = "Cascade Studio is not installed.".into(),
                }),
        );
    }
    frame("studio:page", "Cascade Studio", "Photo, video, audio, 3D, design and office apps, with local AI.", p, body)
}

const PROVIDERS: &[(&str, &str)] =
    &[("cascade", "Cascade"), ("local", "On this computer"), ("meshy", "Meshy"), ("tripo", "Tripo"), ("fal", "fal")];

pub fn meshes_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut row = div().row().gap(8.0);
    for (i, (_, label)) in PROVIDERS.iter().enumerate() {
        row = row.child(
            button(&format!("3d:p:{i}"), label, p.mesh_provider == i)
                .on_click(move |s: &mut State| s.extra.mesh_provider = i),
        );
    }
    let mut body = vec![
        row,
        field("3d:t", &p.mesh_prompt, "Describe the model", |s, v| s.extra.mesh_prompt = v),
        div().row().child(button("3d:go", "Generate", true).on_click(|s: &mut State| {
            let prompt = s.extra.mesh_prompt.trim().to_string();
            if prompt.is_empty() {
                return;
            }
            let provider = PROVIDERS[s.extra.mesh_provider].0;
            let request: Result<meshes::Request, _> =
                serde_json::from_value(serde_json::json!({ "prompt": prompt, "provider": provider }));
            let request = match request {
                Ok(r) => r,
                Err(e) => {
                    s.extra.note = format!("{e}");
                    return;
                }
            };
            let ws = s.workspace.clone();
            match meshes::start(&ws, "native-3d", &request) {
                Ok(mesh) => {
                    s.extra.mesh_prompt.clear();
                    let id = mesh.id.clone();
                    spawn(s, "Generating…", move || {
                        block(meshes::run(&ws, "native-3d", &id, None, &|_: &meshes::Mesh| {}));
                        Box::new(refresh)
                    });
                }
                Err(e) => s.extra.note = format!("{e:#}"),
            }
            refresh(s);
        })),
    ];
    if p.meshes.is_empty() {
        body.push(hint("No models yet."));
    }
    for (i, (id, title, prompt, state)) in p.meshes.iter().enumerate() {
        let (save, gone, name) = (id.clone(), id.clone(), title.clone());
        let actions = div()
            .row()
            .gap(8.0)
            .margin(edges(6.0, 0.0, 0.0, 0.0))
            .child(button(&format!("3d:e:{i}"), "Export .glb", false).on_click(move |s: &mut State| {
                let done =
                    meshes::model(&s.workspace, "native-3d", &save).map_err(|e| format!("{e:#}")).and_then(|bytes| {
                        let dir = s.workspace.join("exports");
                        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                        let clean: String = name
                            .chars()
                            .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
                            .take(60)
                            .collect();
                        let path =
                            dir.join(format!("{}.glb", if clean.trim().is_empty() { "model" } else { clean.trim() }));
                        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
                        Ok(path)
                    });
                s.extra.note = match done {
                    Ok(path) => format!("Saved {}", path.display()),
                    Err(e) => e,
                };
            }))
            .child(button(&format!("3d:x:{i}"), "Remove", false).on_click(move |s: &mut State| {
                if let Err(e) = meshes::remove(&s.workspace, "native-3d", &gone) {
                    s.extra.note = format!("{e:#}");
                }
                refresh(s);
            }));
        body.push(
            card(&format!("3d:{i}"), if title.is_empty() { prompt.clone() } else { title.clone() }, state.clone())
                .child(actions),
        );
    }
    frame("meshes:page", "3D", "Models made from a description, saved as glTF binary.", p, body)
}

fn change(s: &mut State, edit: impl FnOnce(&mut se::Settings)) {
    let Some(mut settings) = s.extra.se.clone() else { return };
    edit(&mut settings);
    if let Err(e) = se::save_settings(&s.workspace, &settings) {
        s.extra.note = format!("{e:#}");
    }
    refresh(s);
}

pub fn search_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let Some(set) = &p.se else {
        return frame(
            "search-settings:page",
            "Cascade Search",
            "Private web search with its own blocker.",
            p,
            vec![hint("Loading…")],
        );
    };
    let toggle = |key: &str, label: &str, on: bool, edit: fn(&mut se::Settings, bool)| {
        button(key, &format!("{label}: {}", if on { "on" } else { "off" }), on)
            .on_click(move |s: &mut State| change(s, |c| edit(c, !on)))
    };
    let mut body = vec![
        div()
            .row()
            .gap(8.0)
            .child(
                button("sr:off", "Safe search off", set.safe_search == se::SafeSearch::Off)
                    .on_click(|s: &mut State| change(s, |c| c.safe_search = se::SafeSearch::Off)),
            )
            .child(
                button("sr:mod", "Moderate", set.safe_search == se::SafeSearch::Moderate)
                    .on_click(|s: &mut State| change(s, |c| c.safe_search = se::SafeSearch::Moderate)),
            )
            .child(
                button("sr:strict", "Strict", set.safe_search == se::SafeSearch::Strict)
                    .on_click(|s: &mut State| change(s, |c| c.safe_search = se::SafeSearch::Strict)),
            ),
        toggle("sr:ai", "AI overview", set.ai_overview, |c, v| c.ai_overview = v),
        toggle("sr:hist", "Remember searches", set.history, |c, v| c.history = v),
        toggle("sr:tab", "Open results in a new tab", set.new_tab, |c, v| c.new_tab = v),
        toggle("sr:ads", "Block ads", set.block_ads, |c, v| c.block_ads = v),
        toggle("sr:trk", "Block trackers", set.block_trackers, |c, v| c.block_trackers = v),
        toggle("sr:bad", "Block malware and phishing", set.block_dangerous, |c, v| c.block_dangerous = v),
        hint("Blocker lists"),
    ];
    for (i, (id, name, on, bundled)) in p.lists.iter().enumerate() {
        let id = id.clone();
        let on = *on;
        body.push(
            button(
                &format!("sr:l:{i}"),
                &format!("{name}{}: {}", if *bundled { " (built in)" } else { "" }, if on { "on" } else { "off" }),
                on,
            )
            .on_click(move |s: &mut State| {
                if let Err(e) = se::lists::set_enabled(&s.workspace, &id, !on) {
                    s.extra.note = format!("{e:#}");
                }
                refresh(s);
            }),
        );
    }
    body.push(div().row().child(button("sr:update", "Update lists", false).on_click(|s: &mut State| {
        let ws = s.workspace.clone();
        spawn(s, "Updating…", move || {
            let _ = block(se::lists::update(&ws));
            Box::new(refresh)
        });
    })));
    body.push(hint("Hidden sites"));
    for (i, site) in set.blocked_sites.iter().enumerate() {
        let gone = site.clone();
        body.push(
            button(&format!("sr:u:{i}"), &format!("{site}  (allow again)"), false)
                .on_click(move |s: &mut State| change(s, |c| c.blocked_sites.retain(|x| *x != gone))),
        );
    }
    body.push(field("sr:site", &p.site, "example.com", |s, v| s.extra.site = v));
    body.push(div().row().child(button("sr:hide", "Hide site", false).on_click(|s: &mut State| {
        let site = s.extra.site.trim().to_string();
        if site.is_empty() {
            return;
        }
        match se::block_site(&s.workspace, &site) {
            Ok(_) => s.extra.site.clear(),
            Err(e) => s.extra.note = format!("{e:#}"),
        }
        refresh(s);
    })));
    body.push(hint("Remembered searches"));
    if p.history.is_empty() {
        body.push(hint(if set.history { "No searches remembered yet." } else { "Search history is off." }));
    } else {
        body.push(div().row().child(button("sr:forget", "Forget all", false).on_click(|s: &mut State| {
            if let Err(e) = se::history::forget(&s.workspace, None) {
                s.extra.note = format!("{e:#}");
            }
            refresh(s);
        })));
    }
    for (i, query) in p.history.iter().enumerate() {
        let gone = query.clone();
        body.push(button(&format!("sr:h:{i}"), &format!("{query}  (forget)"), false).on_click(move |s: &mut State| {
            if let Err(e) = se::history::forget(&s.workspace, Some(&gone)) {
                s.extra.note = format!("{e:#}");
            }
            refresh(s);
        }));
    }
    frame(
        "search-settings:page",
        "Cascade Search",
        "Private web search with its own blocker; it runs inside the app and keeps nothing online.",
        p,
        body,
    )
}

pub fn browser_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let body = vec![
        field("wb:a", &p.address, "Address or search words", |s, v| s.extra.address = v),
        div().row().child(button("wb:go", "Open", true).on_click(|s: &mut State| {
            let text = s.extra.address.trim().to_string();
            if text.is_empty() {
                return;
            }
            let url = if text.starts_with("http://") || text.starts_with("https://") {
                text
            } else if text.contains('.') && !text.contains(' ') {
                format!("https://{text}")
            } else {
                format!("https://duckduckgo.com/?q={}", text.split_whitespace().collect::<Vec<_>>().join("+"))
            };
            let opened = if cfg!(windows) {
                std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", &url]).spawn()
            } else if cfg!(target_os = "macos") {
                std::process::Command::new("open").arg(&url).spawn()
            } else {
                std::process::Command::new("xdg-open").arg(&url).spawn()
            };
            s.extra.note = match opened {
                Ok(_) => format!("Opened {url}"),
                Err(e) => format!("Could not open the browser: {e}"),
            };
        })),
    ];
    frame(
        "browser:page",
        "Browser",
        "Open a page or a search in your system browser. Cascade's own network rules apply only to what Cascade fetches.",
        p,
        body,
    )
}

pub fn terminal_page(s: &State) -> Div<State> {
    let p = &s.extra;
    let mut body = vec![
        field("tm:c", &p.command, "Command, run in the workspace folder", |s, v| s.extra.command = v),
        div().row().child(button("tm:run", "Run", true).on_click(|s: &mut State| {
            let command = s.extra.command.trim().to_string();
            if command.is_empty() {
                return;
            }
            let ws = s.workspace.clone();
            spawn(s, "Running…", move || {
                let ran = if cfg!(windows) {
                    std::process::Command::new("powershell")
                        .args(["-NoProfile", "-NonInteractive", "-Command", &command])
                        .current_dir(&ws)
                        .output()
                } else {
                    std::process::Command::new("sh").args(["-c", &command]).current_dir(&ws).output()
                };
                let text = match ran {
                    Ok(out) => {
                        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
                        text.push_str(&String::from_utf8_lossy(&out.stderr));
                        let lines: Vec<&str> = text.lines().collect();
                        let from = lines.len().saturating_sub(200);
                        format!(
                            "$ {command}\n{}\nexit {}",
                            lines[from..].join("\n"),
                            out.status.code().map_or("signal".to_string(), |c| c.to_string())
                        )
                    }
                    Err(e) => format!("$ {command}\n{e}"),
                };
                Box::new(move |s: &mut State| s.extra.output = text)
            });
        })),
    ];
    if !p.output.is_empty() {
        body.push(card("tm:out", "Output".into(), p.output.clone()));
    }
    frame(
        "terminal:page",
        "Terminal",
        "Run a command in the workspace folder. Each command runs on its own; nothing stays open.",
        p,
        body,
    )
}
