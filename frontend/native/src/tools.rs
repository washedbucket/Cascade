//! The Ideas, Safety and Firewall pages, drawn like the web interface's pages of the same names.
//!
//! - Ideas: the questions kept from chats and projects you deleted (`cascade_cli::scrapbox::ideas`), with search.
//! - Safety: the restore points the assistant saves before it changes files (Restore, Delete) and the audit log of
//!   what it did.
//! - Firewall: the rules of `cascade_cli::network` (add, turn on or off, remove), the tracker switch and the live
//!   log of what the assistant reached, with Clear.

use super::*;
use cascade_cli::security::{audit, restore};
use cascade_cli::{network, scrapbox};
use network::firewall;

#[derive(Default, PartialEq, Clone, Copy)]
enum Tab {
    #[default]
    Restore,
    Audit,
}

#[derive(Default)]
pub struct Panel {
    ideas: Vec<scrapbox::Page>,
    query: String,
    tab: Tab,
    points: Vec<restore::Point>,
    audit: Vec<audit::Entry>,
    rules: Vec<firewall::Rule>,
    trackers: bool,
    log: Vec<firewall::Entry>,
    block: bool,
    target: String,
    note: String,
}

impl Panel {
    pub fn refresh(&mut self, workspace: &std::path::Path) {
        self.ideas = scrapbox::ideas(workspace).unwrap_or_default();
        self.points = restore::list(workspace).unwrap_or_default();
        self.audit = audit::read(workspace, 200).unwrap_or_default();
        if let Ok(policy) = network::load(workspace) {
            self.rules = policy.firewall;
            self.trackers = policy.block_trackers;
        }
        self.log = firewall::log();
    }

    fn save_rules(&mut self, workspace: &std::path::Path) {
        match network::set_firewall(workspace, self.rules.clone(), self.trackers) {
            Ok(policy) => {
                self.rules = policy.firewall;
                self.note.clear();
            }
            Err(e) => self.note = format!("{e:#}"),
        }
        self.refresh(workspace);
    }

    fn add_rule(&mut self, workspace: &std::path::Path) {
        let target = self.target.trim().to_string();
        if target.is_empty() {
            return;
        }
        let rule = serde_json::from_value(serde_json::json!({
            "action": if self.block { "block" } else { "allow" },
            "target": target,
        }));
        match rule {
            Ok(rule) => {
                self.rules.push(rule);
                self.target.clear();
                self.save_rules(workspace);
            }
            Err(e) => self.note = format!("{e:#}"),
        }
    }
}

fn word(value: &impl std::fmt::Debug) -> String {
    format!("{value:?}").to_lowercase()
}

fn day(at: chrono::DateTime<chrono::Utc>) -> String {
    at.with_timezone(&chrono::Local).format("%d %b %Y %H:%M").to_string()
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

fn hint(text: &str) -> Div<State> {
    div().child(t(text.to_string(), 13.0, TEXT3, W::Regular))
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

fn frame(key: &str, title: &str, lede: &str, note: &str, body: Vec<Div<State>>) -> Div<State> {
    let mut column =
        div().column().gap(8.0).width(Length::Fraction(1.0)).max_width(760.0).child(page_head(title, lede));
    if !note.is_empty() {
        column = column.child(t(note.to_string(), 13.0, TEXT2, W::Regular));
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

pub fn ideas_page(s: &State) -> Div<State> {
    let p = &s.tools;
    let q = p.query.trim().to_lowercase();
    let mut body = vec![field("id:q", &p.query, "Search ideas", |s, v| s.tools.query = v)];
    let shown: Vec<&scrapbox::Page> = p
        .ideas
        .iter()
        .filter(|i| q.is_empty() || i.title.to_lowercase().contains(&q) || i.text.to_lowercase().contains(&q))
        .collect();
    if shown.is_empty() {
        body.push(hint("Nothing here yet. Questions from chats and projects you delete are kept here."));
    }
    for (i, idea) in shown.iter().enumerate() {
        let title = idea.title.trim_start_matches("Ideas: ").trim_start_matches("project ").to_string();
        let text: String = idea
            .text
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.contains("#ideas"))
            .take(3)
            .collect::<Vec<_>>()
            .join("\n");
        let ask = text.clone();
        body.push(
            card(&format!("id:{i}"), title, format!("{}\n{text}", day(idea.created)))
                .pointer()
                .hover_background(Color::hex(HOVER))
                .on_click(move |s: &mut State| {
                    s.draft = ask.clone();
                    s.go(Page::Chat);
                }),
        );
    }
    frame(
        "ideas:page",
        "Ideas",
        "What you asked in chats and projects you deleted. Only your own words are kept, encrypted on this computer; answers and file contents are not.",
        "",
        body,
    )
}

pub fn safety_page(s: &State) -> Div<State> {
    let p = &s.tools;
    let tab = |key: &str, label: &str, on: bool, to: Tab| {
        button(key, label, on).on_click(move |s: &mut State| s.tools.tab = to)
    };
    let mut body = vec![
        div()
            .row()
            .gap(8.0)
            .child(tab("sf:restore", "Restore points", p.tab == Tab::Restore, Tab::Restore))
            .child(tab("sf:audit", "Audit log", p.tab == Tab::Audit, Tab::Audit)),
    ];
    if p.tab == Tab::Restore {
        if p.points.is_empty() {
            body.push(hint("No restore points. Cascade saves one before the assistant changes or deletes files."));
        }
        for point in p.points.iter().rev() {
            let (open, gone) = (point.id.clone(), point.id.clone());
            let files = point
                .files
                .iter()
                .take(3)
                .map(|f| f.path.rsplit(['/', '\\']).next().unwrap_or("").to_string())
                .collect::<Vec<_>>()
                .join(", ");
            let detail = format!(
                "{} · {} file{}{}{}",
                day(point.created),
                point.files.len(),
                if point.files.len() == 1 { "" } else { "s" },
                if point.restored { " · restored" } else { "" },
                if files.is_empty() { String::new() } else { format!(" · {files}") }
            );
            let actions = div()
                .row()
                .gap(8.0)
                .margin(edges(6.0, 0.0, 0.0, 0.0))
                .child(button(&format!("sf:r:{}", point.id), "Restore", false).on_click(move |s: &mut State| {
                    let ws = s.workspace.clone();
                    s.tools.note = match restore::restore(&ws, &open) {
                        Ok(done) => format!("Restored {} files", done.rewritten.len() + done.removed.len()),
                        Err(e) => format!("{e:#}"),
                    };
                    s.tools.refresh(&ws);
                }))
                .child(button(&format!("sf:d:{}", point.id), "Delete", false).on_click(move |s: &mut State| {
                    let ws = s.workspace.clone();
                    if let Err(e) = restore::delete(&ws, &gone) {
                        s.tools.note = format!("{e:#}");
                    }
                    s.tools.refresh(&ws);
                }));
            body.push(card(&format!("sf:p:{}", point.id), point.label.clone(), detail).child(actions));
        }
    } else {
        if p.audit.is_empty() {
            body.push(hint("Nothing has been recorded yet."));
        }
        for (i, e) in p.audit.iter().rev().enumerate() {
            let what = format!("{} {}", word(&e.action.kind), e.action.tool);
            let detail = format!(
                "{} · {} · risk {} · {}\n{}",
                day(e.at),
                e.actor,
                word(&e.risk),
                word(&e.decision),
                e.action.target
            );
            body.push(card(&format!("sf:a:{i}"), what, detail));
        }
    }
    frame("safety:page", "Safety", "Undo what the assistant changed and read every action it took.", &p.note, body)
}

pub fn firewall_page(s: &State) -> Div<State> {
    let p = &s.tools;
    let mut body = vec![
        div()
            .row()
            .gap(8.0)
            .child(button("fw:block", "Block", p.block).on_click(|s: &mut State| s.tools.block = true))
            .child(button("fw:allow", "Allow", !p.block).on_click(|s: &mut State| s.tools.block = false)),
        field("fw:target", &p.target, "example.com, *.ads.net, 203.0.113.0/24 or * for every host", |s, v| {
            s.tools.target = v
        }),
        div()
            .row()
            .gap(8.0)
            .child(button("fw:add", "Add rule", true).on_click(|s: &mut State| {
                let ws = s.workspace.clone();
                s.tools.add_rule(&ws);
            }))
            .child(
                button("fw:trackers", if p.trackers { "Trackers blocked" } else { "Trackers allowed" }, false)
                    .on_click(|s: &mut State| {
                        let ws = s.workspace.clone();
                        s.tools.trackers = !s.tools.trackers;
                        s.tools.save_rules(&ws);
                    }),
            ),
    ];
    for (i, rule) in p.rules.iter().enumerate() {
        let detail = format!(
            "{}{}",
            if rule.enabled { "on" } else { "off" },
            if rule.note.is_empty() { String::new() } else { format!(" · {}", rule.note) }
        );
        let actions = div()
            .row()
            .gap(8.0)
            .margin(edges(6.0, 0.0, 0.0, 0.0))
            .child(button(&format!("fw:t:{i}"), if rule.enabled { "Turn off" } else { "Turn on" }, false).on_click(
                move |s: &mut State| {
                    let ws = s.workspace.clone();
                    if let Some(r) = s.tools.rules.get_mut(i) {
                        r.enabled = !r.enabled;
                    }
                    s.tools.save_rules(&ws);
                },
            ))
            .child(button(&format!("fw:x:{i}"), "Remove", false).on_click(move |s: &mut State| {
                let ws = s.workspace.clone();
                if i < s.tools.rules.len() {
                    s.tools.rules.remove(i);
                }
                s.tools.save_rules(&ws);
            }));
        body.push(card(&format!("fw:r:{i}"), format!("{} {}", word(&rule.action), rule.target), detail).child(actions));
    }
    body.push(
        div()
            .row()
            .gap(8.0)
            .margin(edges(10.0, 0.0, 0.0, 0.0))
            .child(button("fw:refresh", "Refresh log", false).on_click(|s: &mut State| {
                let ws = s.workspace.clone();
                s.tools.refresh(&ws);
            }))
            .child(button("fw:clear", "Clear log", false).on_click(|s: &mut State| {
                firewall::clear_log();
                s.tools.log.clear();
            })),
    );
    for (i, e) in p.log.iter().take(80).enumerate() {
        let target = match e.port {
            Some(port) => format!("{}:{port}", e.host),
            None => e.host.clone(),
        };
        let detail = format!("{} · {} · {}", day(e.at), word(&e.part), e.rule.clone().unwrap_or_default());
        body.push(card(
            &format!("fw:l:{i}"),
            format!("{} {target}", if e.blocked { "Blocked" } else { "Allowed" }),
            detail,
        ));
    }
    frame(
        "firewall:page",
        "Firewall",
        "Choose which hosts each part of Cascade may reach. Blocked requests never leave this computer.",
        &p.note,
        body,
    )
}
