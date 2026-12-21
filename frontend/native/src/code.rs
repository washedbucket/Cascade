//! The Code page of the phone and native builds: a file browser and a small text editor.
//!
//! Roots:
//!
//! - Repositories: `<workspace>/repos`, filled by the Git page.
//! - Files: `imports(workspace)`. iOS uses `$HOME/Documents` (visible in the Files app, where other apps can drop
//!   files), Android uses `<workspace>/imports` (filled by `NrlActivity`), desktop uses `<workspace>/files`.
//!
//! Symlinks and `.git` are never listed, and browsing cannot leave the two roots.
//!
//! Editing:
//!
//! Text files up to 64 KB (`LIMIT`) open in a text area with Save, two tap Delete, Export (Android) and "Ask in chat".
//! A `.pdf` opens as its text, read through the Studio office crate (`office::pdf_text`), and cannot be saved.
//! New file and New folder accept a plain name only, and never overwrite.
//!
//! Import:
//!
//! Android shows "Import from another app", which opens the system file picker (`nrl::platform::android::pick_files`).
//! iOS shows where to put files in the Files app instead.

use super::*;
use std::path::Path;

const LIMIT: u64 = 64 * 1024;

#[derive(Default)]
pub struct Panel {
    dir: Option<PathBuf>,
    file: Option<PathBuf>,
    text: String,
    saved: String,
    name: String,
    confirm: bool,
    pub note: String,
    entries: Vec<(PathBuf, bool)>,
}

pub fn imports(workspace: &Path) -> PathBuf {
    if cfg!(target_os = "ios") {
        std::env::var_os("HOME").map_or_else(|| workspace.to_path_buf(), PathBuf::from).join("Documents")
    } else if cfg!(target_os = "android") {
        workspace.join("imports")
    } else {
        workspace.join("files")
    }
}

fn leaf(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

impl Panel {
    pub fn refresh(&mut self, workspace: &Path) {
        self.confirm = false;
        let Some(dir) = &self.dir else {
            self.entries.clear();
            return;
        };
        self.entries = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let kind = e.file_type().ok()?;
                (!kind.is_symlink() && e.file_name() != ".git").then(|| (e.path(), kind.is_dir()))
            })
            .collect();
        self.entries.sort_by_key(|(p, folder)| (!folder, leaf(p).to_lowercase()));
        if !dir.starts_with(workspace.join("repos")) && !dir.starts_with(imports(workspace)) {
            self.dir = None;
            self.entries.clear();
        }
    }

    fn enter(&mut self, workspace: &Path, dir: PathBuf) {
        let _ = std::fs::create_dir_all(&dir);
        self.dir = Some(dir);
        self.note.clear();
        self.refresh(workspace);
    }

    fn up(&mut self, workspace: &Path) {
        self.note.clear();
        if self.file.take().is_some() {
            return self.refresh(workspace);
        }
        let Some(dir) = self.dir.take() else { return };
        if dir != workspace.join("repos") && dir != imports(workspace) {
            self.dir = dir.parent().map(Path::to_path_buf);
        }
        self.refresh(workspace);
    }

    fn open(&mut self, path: PathBuf) {
        self.confirm = false;
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
            let pages = path
                .to_str()
                .ok_or_else(|| "Unreadable path".to_string())
                .and_then(|p| office::pdf_text(p.to_string()));
            self.saved.clear();
            self.text.clear();
            self.note.clear();
            match pages {
                Ok(pages) => {
                    self.text = pages.join("\n\n").chars().take(LIMIT as usize).collect();
                    self.saved = self.text.clone();
                    self.note = format!("PDF text (read only), pages: {}", pages.len());
                }
                Err(e) => self.note = e,
            }
            self.file = Some(path);
            return;
        }
        let read = std::fs::metadata(&path).map_err(|e| e.to_string()).and_then(|m| {
            if m.len() > LIMIT {
                Err("Too large to edit here (64 KB limit)".to_string())
            } else {
                std::fs::read_to_string(&path).map_err(|_| "Not a text file".to_string())
            }
        });
        match read {
            Ok(text) => {
                self.saved = text.clone();
                self.text = text;
                self.note.clear();
            }
            Err(e) => {
                self.saved.clear();
                self.text.clear();
                self.note = e;
            }
        }
        self.file = Some(path);
    }

    fn save(&mut self) {
        let Some(file) = &self.file else { return };
        if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
            self.note = "PDF files are read only".into();
            return;
        }
        match std::fs::write(file, &self.text) {
            Ok(()) => {
                self.saved = self.text.clone();
                self.note = "Saved".into();
            }
            Err(e) => self.note = e.to_string(),
        }
    }

    fn create(&mut self, workspace: &Path, folder: bool) {
        let name = self.name.trim().to_string();
        let Some(dir) = &self.dir else { return };
        if name.is_empty() || name.contains(['/', '\\']) || name == "." || name == ".." {
            self.note = "Type a plain name".into();
            return;
        }
        let path = dir.join(&name);
        let made = if folder { std::fs::create_dir(&path) } else { std::fs::File::create_new(&path).map(|_| ()) };
        match made {
            Ok(()) => {
                self.name.clear();
                self.note.clear();
                if !folder {
                    self.open(path);
                }
            }
            Err(e) => self.note = e.to_string(),
        }
        self.refresh(workspace);
    }

    fn delete(&mut self, workspace: &Path) {
        if !self.confirm {
            self.confirm = true;
            return;
        }
        let Some(file) = self.file.take() else { return };
        self.note = std::fs::remove_file(&file).map_or_else(|e| e.to_string(), |()| format!("Deleted {}", leaf(&file)));
        self.refresh(workspace);
    }
}

fn entry(key: &str, title: String, detail: &str) -> Div<State> {
    div()
        .key(key)
        .row()
        .gap(10.0)
        .align_items(Align::Center)
        .padding(Edges::xy(12.0, 10.0))
        .radius(10.0)
        .background(Color::hex(SIDE))
        .hover_background(Color::hex(HOVER))
        .pointer()
        .child(div().column().grow().child(t(title, 14.0, TEXT, W::Book)))
        .child(tn(detail, 12.0, TEXT3, W::Regular))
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

fn importer() -> Option<Div<State>> {
    #[cfg(target_os = "android")]
    return Some(div().row().child(button("code:import", "Import from another app", true).on_click(
        |s: &mut State| {
            if !nrl::platform::android::pick_files() {
                s.code.note = "The file picker could not be opened".into();
            }
        },
    )));
    #[cfg(target_os = "ios")]
    return Some(div().row().child(t(
        "Share a file to Cascade, or copy it into Cascade in the Files app.",
        13.0,
        TEXT3,
        W::Regular,
    )));
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    None
}

pub fn view(s: &State) -> Div<State> {
    let p = &s.code;
    let mut body = div().column().gap(8.0).width(Length::Fraction(1.0)).max_width(900.0);
    if p.dir.is_some() {
        body = body.child(
            div()
                .row()
                .gap(8.0)
                .child(button("code:up", "Back", false).on_click(|s: &mut State| s.code.up(&s.workspace))),
        );
    } else {
        body = body.child(page_head("Code", "Files and repositories kept on this device."));
    }
    if !p.note.is_empty() {
        body = body.child(t(p.note.clone(), 13.0, TEXT2, W::Regular));
    }
    if let Some(file) = &p.file {
        let changed = if p.text != p.saved { " (edited)" } else { "" };
        let rows = p.text.lines().count().clamp(12, 2000) as u32 + 2;
        let mut actions = div()
            .row()
            .gap(8.0)
            .child(button("code:save", "Save", true).on_click(|s: &mut State| s.code.save()))
            .child(
                button("code:delete", if p.confirm { "Tap again to delete" } else { "Delete" }, false)
                    .on_click(|s: &mut State| s.code.delete(&s.workspace)),
            );
        #[cfg(target_os = "android")]
        {
            actions = actions.child(button("code:export", "Export", false).on_click(|s: &mut State| {
                if let Some(path) = s.code.file.as_ref().and_then(|f| f.to_str()) {
                    nrl::platform::android::export_file(path);
                }
            }));
        }
        actions = actions.child(button("code:ask", "Ask in chat", false).on_click(|s: &mut State| {
            let Some(file) = &s.code.file else { return };
            let prompt = format!("File {}:\n\n{}\n\nExplain this file.", leaf(file), s.code.text);
            s.new_chat();
            s.draft = prompt;
            s.send();
        }));
        body = body.child(t(format!("{}{changed}", leaf(file)), 18.0, ACCENT, W::Semi)).child(actions).child(
            Element::from(
                nrl::ui::textarea(&format!("code:text:{}", file.display()), &p.text, rows, |s: &mut State, v| {
                    s.code.text = v
                })
                .look(look())
                .text_size(13.0),
            ),
        );
    } else if p.dir.is_some() {
        body = body
            .child(
                div().row().child(
                    input("code:name", &p.name, |s: &mut State, v| s.code.name = v)
                        .placeholder("New name")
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
                        button("code:new", "New file", false)
                            .on_click(|s: &mut State| s.code.create(&s.workspace, false)),
                    )
                    .child(
                        button("code:mkdir", "New folder", false)
                            .on_click(|s: &mut State| s.code.create(&s.workspace, true)),
                    ),
            );
        if let Some(import) = importer().filter(|_| p.dir.as_deref() == Some(imports(&s.workspace).as_path())) {
            body = body.child(import);
        }
        for (path, folder) in p.entries.iter().take(500) {
            let (target, folder) = (path.clone(), *folder);
            body = body.child(
                entry(&format!("code:entry:{}", path.display()), leaf(path), if folder { "folder" } else { "" })
                    .on_click(move |s: &mut State| {
                        if folder {
                            s.code.enter(&s.workspace, target.clone());
                        } else {
                            s.code.open(target.clone());
                        }
                    }),
            );
        }
    } else {
        body = body
            .child(
                entry("code:repos", "Repositories".into(), "cloned with Git")
                    .on_click(|s: &mut State| s.code.enter(&s.workspace, s.workspace.join("repos"))),
            )
            .child(
                entry("code:files", "Files".into(), "imported and your own")
                    .on_click(|s: &mut State| s.code.enter(&s.workspace, imports(&s.workspace))),
            );
        if let Some(import) = importer() {
            body = body.child(import);
        }
    }
    div()
        .column()
        .align_items(Align::Center)
        .grow()
        .padding(edges(20.0, 16.0, 40.0, 16.0))
        .key("code:page")
        .scroll()
        .child(body.no_shrink())
}
