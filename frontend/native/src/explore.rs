//! The Academic and Patents pages: papers from OpenAlex or arXiv and patents from Google Patents, found with
//! `cascade_cli::explore`. Searching allows the source's hosts first (as the Search page does) and sends only the
//! search words. A result's "Ask Cascade" puts a question about it in the chat box. The link is shown in the card, as
//! the native app has no browser tab to open it in.

use super::*;
use cascade_cli::explore::{self, Paper, Patent, Sort, Vertical};
use std::sync::Mutex;

enum Done {
    Papers(Vec<Paper>),
    Patents(usize, Vec<Patent>),
    Fail(String),
}

static DONE: Mutex<Option<Done>> = Mutex::new(None);

#[derive(Default)]
pub struct Panel {
    query: String,
    source_arxiv: bool,
    sort: u8,
    papers: Option<Vec<Paper>>,
    patents: Option<Vec<Patent>>,
    total: usize,
    working: bool,
    note: String,
}

fn sort_of(n: u8) -> Sort {
    match n {
        1 => Sort::Cited,
        2 => Sort::Newest,
        _ => Sort::Relevance,
    }
}

fn block<T>(future: impl std::future::Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(future)
}

impl Panel {
    fn search(&mut self, workspace: &std::path::Path, patents: bool) {
        let query = self.query.trim().to_string();
        if query.is_empty() || self.working {
            return;
        }
        let vertical = if patents { Vertical::Patents } else { Vertical::Academic };
        if let Err(e) = super::allow(workspace, vertical.hosts()) {
            self.note = e;
            return;
        }
        self.working = true;
        self.note = "Searching…".into();
        let (workspace, arxiv, sort) = (workspace.to_path_buf(), self.source_arxiv, sort_of(self.sort));
        std::thread::spawn(move || {
            let done = if patents {
                block(explore::patents(&workspace, &query, sort)).map(|(total, list)| Done::Patents(total, list))
            } else {
                block(explore::papers(&workspace, &query, if arxiv { "arxiv" } else { "openalex" }, sort))
                    .map(Done::Papers)
            };
            *DONE.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(done.unwrap_or_else(|e| Done::Fail(format!("{e:#}"))));
        });
    }
}

pub fn poll(s: &mut State) -> bool {
    let Some(done) = DONE.lock().unwrap_or_else(|e| e.into_inner()).take() else { return false };
    let p = &mut s.explore;
    p.working = false;
    p.note.clear();
    match done {
        Done::Papers(list) => {
            if list.is_empty() {
                p.note = "No papers found.".into();
            }
            p.papers = Some(list);
        }
        Done::Patents(total, list) => {
            if list.is_empty() {
                p.note = "No patents found.".into();
            }
            p.total = total;
            p.patents = Some(list);
        }
        Done::Fail(e) => p.note = e,
    }
    true
}

pub fn clear(s: &mut State) {
    s.explore.note.clear();
}

fn card(key: String, meta: String, title: String, detail: String, ask: String) -> Div<State> {
    div()
        .key(&key)
        .column()
        .gap(4.0)
        .padding(Edges::xy(12.0, 10.0))
        .radius(10.0)
        .background(Color::hex(SIDE))
        .child(t(meta, 12.0, TEXT3, W::Regular))
        .child(t(title, 15.0, TEXT, W::Medium))
        .child(t(detail, 13.0, TEXT2, W::Regular))
        .child(div().row().margin(edges(4.0, 0.0, 0.0, 0.0)).child(
            button(&format!("{key}:ask"), "Ask Cascade", false).on_click(move |s: &mut State| {
                s.draft = ask.clone();
                s.go(Page::Chat);
            }),
        ))
}

fn cut(text: &str, n: usize) -> String {
    if text.chars().count() > n {
        format!("{}…", text.chars().take(n - 1).collect::<String>())
    } else {
        text.to_string()
    }
}

fn controls(s: &State, patents: bool) -> Div<State> {
    let p = &s.explore;
    let chip = |key: &str, label: &str, on: bool, set: fn(&mut State)| button(key, label, on).on_click(set);
    let mut row = div().row().gap(8.0).child(
        input("ex:q", &p.query, |s: &mut State, v| s.explore.query = v)
            .placeholder(if patents {
                "Describe an invention, or search a number, company or inventor"
            } else {
                "Search papers"
            })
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
    );
    row = row.child(button("ex:go", "Search", true).on_click(move |s: &mut State| {
        let ws = s.workspace.clone();
        s.explore.search(&ws, patents);
    }));
    let mut chips = div().row().gap(8.0);
    if !patents {
        chips = chips
            .child(chip("ex:openalex", "OpenAlex", !p.source_arxiv, |s| s.explore.source_arxiv = false))
            .child(chip("ex:arxiv", "arXiv", p.source_arxiv, |s| {
                s.explore.source_arxiv = true;
                if s.explore.sort == 1 {
                    s.explore.sort = 0;
                }
            }));
    }
    chips = chips.child(chip("ex:rel", "Relevant", p.sort == 0, |s| s.explore.sort = 0));
    if !patents && !p.source_arxiv {
        chips = chips.child(chip("ex:cited", "Most cited", p.sort == 1, |s| s.explore.sort = 1));
    }
    chips = chips.child(chip("ex:new", "Newest", p.sort == 2, |s| s.explore.sort = 2));
    div().column().gap(8.0).child(row).child(chips)
}

fn frame(key: &str, title: &str, lede: &str, s: &State, patents: bool, cards: Vec<Div<State>>) -> Div<State> {
    let mut column = div()
        .column()
        .gap(8.0)
        .width(Length::Fraction(1.0))
        .max_width(760.0)
        .child(page_head(title, lede))
        .child(controls(s, patents));
    if !s.explore.note.is_empty() {
        column = column.child(t(s.explore.note.clone(), 13.0, TEXT2, W::Regular));
    }
    for c in cards {
        column = column.child(c);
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

pub fn academic_page(s: &State) -> Div<State> {
    let cards = s
        .explore
        .papers
        .iter()
        .flatten()
        .enumerate()
        .map(|(i, p)| {
            let meta = format!(
                "{}{}{}",
                if p.venue.is_empty() { &p.source } else { &p.venue },
                p.year.map(|y| format!(" · {y}")).unwrap_or_default(),
                p.citations.map(|c| format!(" · {c} citations")).unwrap_or_default()
            );
            let authors = format!(
                "{}{}",
                p.authors.iter().take(5).cloned().collect::<Vec<_>>().join(", "),
                if p.authors.len() > 5 { " et al." } else { "" }
            );
            let detail = format!("{authors}\n{}\n{}", cut(&p.summary, 300), p.url);
            let ask = format!(
                "Explain this paper in plain words, its method, findings and limits: \"{}\" ({}){}",
                p.title,
                p.url,
                if p.summary.is_empty() { String::new() } else { format!("\n\nAbstract: {}", p.summary) }
            );
            card(format!("ac:{i}"), meta, p.title.clone(), detail, ask)
        })
        .collect();
    frame(
        "academic:page",
        "Academic",
        "Search papers through OpenAlex or arXiv. Only your search words are sent.",
        s,
        false,
        cards,
    )
}

pub fn patents_page(s: &State) -> Div<State> {
    let mut cards: Vec<Div<State>> = Vec::new();
    if s.explore.patents.is_some() && s.explore.total > 0 {
        cards.push(div().child(t(format!("About {} patents", s.explore.total), 13.0, TEXT3, W::Regular)));
    }
    cards.extend(s.explore.patents.iter().flatten().enumerate().map(|(i, p)| {
        let meta =
            format!("{}{}", p.number, if p.assignee.is_empty() { String::new() } else { format!(" · {}", p.assignee) });
        let dates =
            [("Priority", &p.priority), ("Filed", &p.filed), ("Granted", &p.granted), ("Published", &p.published)]
                .iter()
                .filter(|(_, v)| !v.is_empty())
                .map(|(k, v)| format!("{k} {v}"))
                .collect::<Vec<_>>()
                .join(" · ");
        let detail = format!(
            "{}{}\n{}\n{}",
            if p.inventors.is_empty() { String::new() } else { format!("Inventors: {}\n", p.inventors) },
            p.snippet,
            dates,
            p.url
        );
        let ask =
            format!("Explain what this patent claims, in plain words: \"{}\" ({})\n\n{}", p.title, p.url, p.snippet);
        card(format!("pt:{i}"), meta, p.title.clone(), detail, ask)
    }));
    frame(
        "patents:page",
        "Patents",
        "Search patents and applications worldwide through Google Patents. Only your search words are sent.",
        s,
        true,
        cards,
    )
}
