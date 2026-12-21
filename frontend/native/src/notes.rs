//! The Notes and Artifacts pages.
//!
//! - `view`: Markdown notes in `<workspace>/notes`, stored and searched by the Studio notes crate (`cascade_notes::Vault`).
//!   Search, create by title, edit, Save and two tap Delete.
//! - `shelf`: the documents and code the models made in chats (`cascade_cli::artifacts`): list, read the current
//!   version (first 20000 characters) and two tap Delete.

use super::*;
use cascade_cli::artifacts::{self, Artifact};
use cascade_notes::Vault;

#[derive(Default)]
pub struct Panel {
    query: String,
    name: String,
    list: Vec<(String, String, String)>,
    open: Option<String>,
    text: String,
    saved: String,
    confirm: bool,
    note: String,
    artifacts: Vec<Artifact>,
    shown: Option<(String, String, String)>,
}

fn vault(workspace: &std::path::Path) -> Result<Vault, String> {
    let root = workspace.join("notes");
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    Vault::open(&root).map_err(|e| format!("{e:#}"))
}

impl Panel {
    pub fn refresh(&mut self, workspace: &std::path::Path) {
        self.confirm = false;
        let listed = vault(workspace).and_then(|v| {
            let query = self.query.trim();
            if query.is_empty() {
                v.list()
                    .map(|all| all.into_iter().map(|n| (n.path, n.title, n.tags.join(" "))).collect())
                    .map_err(|e| format!("{e:#}"))
            } else {
                v.search(query, 50)
                    .map(|all| all.into_iter().map(|h| (h.path, h.title, h.snippet)).collect())
                    .map_err(|e| format!("{e:#}"))
            }
        });
        match listed {
            Ok(list) => self.list = list,
            Err(e) => self.note = e,
        }
    }

    pub fn refresh_artifacts(&mut self, workspace: &std::path::Path) {
        self.confirm = false;
        self.artifacts = artifacts::list(workspace, None).unwrap_or_default();
    }

    fn open(&mut self, workspace: &std::path::Path, path: String) {
        self.confirm = false;
        self.note.clear();
        match vault(workspace).and_then(|v| v.read(&path).map_err(|e| format!("{e:#}"))) {
            Ok(text) => {
                self.saved = text.clone();
                self.text = text;
                self.open = Some(path);
            }
            Err(e) => self.note = e,
        }
    }

    fn create(&mut self, workspace: &std::path::Path) {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            self.note = "Type a title".into();
            return;
        }
        match vault(workspace).and_then(|v| v.create("", &name, &format!("# {name}\n\n")).map_err(|e| format!("{e:#}")))
        {
            Ok(path) => {
                self.name.clear();
                self.open(workspace, path);
            }
            Err(e) => self.note = e,
        }
    }

    fn save(&mut self, workspace: &std::path::Path) {
        let Some(path) = &self.open else { return };
        match vault(workspace).and_then(|v| v.write(path, &self.text).map_err(|e| format!("{e:#}"))) {
            Ok(()) => {
                self.saved = self.text.clone();
                self.note = "Saved".into();
            }
            Err(e) => self.note = e,
        }
    }

    fn delete(&mut self, workspace: &std::path::Path) {
        if !self.confirm {
            self.confirm = true;
            return;
        }
        let Some(path) = self.open.take() else { return };
        self.note = vault(workspace)
            .and_then(|v| v.delete(&path).map_err(|e| format!("{e:#}")))
            .map_or_else(|e| e, |()| "Deleted".into());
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
        .hover_background(Color::hex(HOVER))
        .pointer()
        .child(t(title, 14.0, TEXT, W::Book))
        .child(t(detail, 12.0, TEXT3, W::Regular))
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

pub fn view(s: &State) -> Div<State> {
    let p = &s.notes;
    let mut body = div().column().gap(8.0).width(Length::Fraction(1.0)).max_width(760.0);
    if p.open.is_none() {
        body = body.child(page_head("Notes", "Markdown notes kept on this device, with links and tags."));
    }
    if !p.note.is_empty() {
        body = body.child(t(p.note.clone(), 13.0, TEXT2, W::Regular));
    }
    if let Some(path) = &p.open {
        let rows = p.text.lines().count().clamp(14, 2000) as u32 + 2;
        let changed = if p.text != p.saved { " (edited)" } else { "" };
        body = body
            .child(
                div()
                    .row()
                    .gap(8.0)
                    .child(button("notes:back", "Back", false).on_click(|s: &mut State| {
                        s.notes.open = None;
                        s.notes.note.clear();
                        s.notes.refresh(&s.workspace);
                    }))
                    .child(button("notes:save", "Save", true).on_click(|s: &mut State| s.notes.save(&s.workspace)))
                    .child(
                        button("notes:delete", if p.confirm { "Tap again to delete" } else { "Delete" }, false)
                            .on_click(|s: &mut State| s.notes.delete(&s.workspace)),
                    ),
            )
            .child(t(format!("{path}{changed}"), 16.0, ACCENT, W::Semi))
            .child(Element::from(
                nrl::ui::textarea(&format!("notes:text:{path}"), &p.text, rows, |s: &mut State, v| s.notes.text = v)
                    .look(look())
                    .text_size(14.0),
            ));
    } else {
        body = body
            .child(
                div().row().child(
                    input("notes:query", &p.query, |s: &mut State, v| {
                        s.notes.query = v;
                        s.notes.refresh(&s.workspace);
                    })
                    .placeholder("Search notes")
                    .look(look())
                    .text_size(14.0)
                    .grow()
                    .height(Length::Px(40.0)),
                ),
            )
            .child(
                div()
                    .row()
                    .gap(8.0)
                    .child(
                        input("notes:name", &p.name, |s: &mut State, v| s.notes.name = v)
                            .placeholder("New note title")
                            .look(look())
                            .text_size(14.0)
                            .grow()
                            .height(Length::Px(40.0)),
                    )
                    .child(button("notes:new", "Create", true).on_click(|s: &mut State| s.notes.create(&s.workspace))),
            );
        if p.list.is_empty() {
            body = body.child(t("No notes yet.", 13.0, TEXT3, W::Regular));
        }
        for (path, title, detail) in p.list.iter().take(200) {
            let target = path.clone();
            body = body.child(
                row(&format!("notes:item:{path}"), title.clone(), detail.clone())
                    .on_click(move |s: &mut State| s.notes.open(&s.workspace, target.clone())),
            );
        }
    }
    frame("notes:page", body)
}

pub fn shelf(s: &State) -> Div<State> {
    let p = &s.notes;
    let mut body = div().column().gap(8.0).width(Length::Fraction(1.0)).max_width(760.0);
    if let Some((id, title, content)) = &p.shown {
        let gone = id.clone();
        body = body
            .child(
                div()
                    .row()
                    .gap(8.0)
                    .child(button("art:back", "Back", false).on_click(|s: &mut State| {
                        s.notes.shown = None;
                        s.notes.confirm = false;
                    }))
                    .child(
                        button("art:delete", if p.confirm { "Tap again to delete" } else { "Delete" }, false).on_click(
                            move |s: &mut State| {
                                if !s.notes.confirm {
                                    s.notes.confirm = true;
                                    return;
                                }
                                if let Err(e) = artifacts::delete(&s.workspace, &gone) {
                                    s.error = Some(format!("{e:#}"));
                                }
                                s.notes.shown = None;
                                s.notes.refresh_artifacts(&s.workspace);
                            },
                        ),
                    ),
            )
            .child(t(title.clone(), 18.0, ACCENT, W::Semi))
            .child(t(content.clone(), 13.0, TEXT, W::Regular));
    } else {
        body = body.child(page_head("Artifacts", "Documents and code the models have made in your chats."));
        if p.artifacts.is_empty() {
            body = body.child(t("Nothing yet.", 13.0, TEXT3, W::Regular));
        }
        for a in p.artifacts.iter().take(200) {
            let (id, title) = (a.id.clone(), a.title.clone());
            body =
                body.child(row(&format!("art:{}", a.id), a.title.clone(), format!("version {}", a.current)).on_click(
                    move |s: &mut State| match artifacts::content(&s.workspace, &id, None) {
                        Ok(content) => {
                            s.notes.shown = Some((id.clone(), title.clone(), content.chars().take(20_000).collect()))
                        }
                        Err(e) => s.error = Some(format!("{e:#}")),
                    },
                ));
        }
    }
    frame("art:page", body)
}
