//! The native Git page. Phones have no `git` program and no project folder, so repositories live in `<workspace>/repos/<name>` and are made here: cloned over HTTPS or created empty.
//!
//! - `Panel`: the page's inputs and a cached snapshot (status, branches, last 30 commits, repository list). The view only reads the cache; `refresh` reloads it after every action.
//! - Local work (status, stage, unstage, commit, branches, switch, log) goes through `cascade_cli::git`, so the same path checks and staged-secret refusal as the desktop apply.
//! - Clone, pull and push use `git-remote` on a background thread. `poll` collects the result in the window's update step.
//! - `client` allows the remote's host in the network policy before talking to it. The person asked for it by pressing Clone, Pull or Push.
//! - Pull is fetch followed by a fast-forward only merge of `origin/<branch>`.
//! - The token is kept in memory only. It is sent as the password of user `x-access-token`.
//! - A repository without `user.name` and `user.email` gets a "Who are you?" form that writes them to the repository's config.

use super::*;
use cascade_cli::git;
use git_lib::{Repository, ops, remote};
use std::future::Future;
use std::path::Path;
use std::sync::Mutex;

static DONE: Mutex<Option<Result<String, String>>> = Mutex::new(None);

#[derive(Default)]
pub struct Panel {
    repo: Option<PathBuf>,
    url: String,
    name: String,
    message: String,
    branch: String,
    token: String,
    author: String,
    email: String,
    note: String,
    working: bool,
    identified: bool,
    status: Option<git::Status>,
    branches: Vec<(String, bool)>,
    log: Vec<git::Commit>,
    repos: Vec<PathBuf>,
}

fn wait<T>(work: impl Future<Output = anyhow::Result<T>>) -> Result<T, String> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    runtime.block_on(work).map_err(|e| format!("{e:#}"))
}

fn background(work: impl FnOnce() -> Result<String, String> + Send + 'static) {
    std::thread::spawn(move || {
        let out = work();
        *DONE.lock().unwrap_or_else(|e| e.into_inner()) = Some(out);
    });
}

fn home_of(workspace: &Path) -> PathBuf {
    workspace.join("repos")
}

fn folder_name(url: &str) -> String {
    let last = url.trim().trim_end_matches('/').rsplit(['/', ':']).next().unwrap_or("");
    let last = last.strip_suffix(".git").unwrap_or(last);
    last.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect::<String>()
        .trim_matches('.')
        .to_string()
}

fn client(workspace: &Path, url: &str) -> Result<netwrd::client::Client, String> {
    let host = git::remote_host(url).ok_or("use an https:// repository address")?;
    super::allow(workspace, &[&host])?;
    let policy = cascade_cli::network::load(workspace).map_err(|e| format!("{e:#}"))?;
    let options = netwrd::client::Options { read_timeout: std::time::Duration::from_secs(300), ..Default::default() };
    Ok(netwrd::client::Client::new(policy, netwrd::Destination::Public, options))
}

fn auth(token: &str) -> Option<remote::Auth> {
    (!token.is_empty()).then(|| remote::Auth { username: "x-access-token".into(), password: token.into() })
}

pub fn clone_repo(workspace: &Path, url: &str, token: &str) -> Result<PathBuf, String> {
    let url = url.trim();
    let name = folder_name(url);
    if name.is_empty() {
        return Err("Paste a repository address".into());
    }
    let client = client(workspace, url)?;
    let dir = home_of(workspace).join(name);
    std::fs::create_dir_all(home_of(workspace)).map_err(|e| e.to_string())?;
    wait(remote::clone(&client, url, &dir, auth(token).as_ref(), None))?;
    Ok(dir)
}

pub fn init_repo(workspace: &Path) -> Result<(), String> {
    Repository::init(workspace, false, "main").map(|_| ()).map_err(|e| format!("{e:#}"))
}

pub fn repo_dir(workspace: &Path) -> PathBuf {
    if workspace.join(".git").exists() {
        return workspace.to_path_buf();
    }
    let mut repos: Vec<PathBuf> = std::fs::read_dir(home_of(workspace))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join(".git").is_dir())
        .collect();
    repos.sort();
    repos.into_iter().next().unwrap_or_else(|| workspace.to_path_buf())
}

pub fn poll(s: &mut State) -> bool {
    let Some(done) = DONE.lock().unwrap_or_else(|e| e.into_inner()).take() else { return false };
    s.git.working = false;
    s.git.note = done.unwrap_or_else(|e| e);
    s.git.refresh(&s.workspace);
    true
}

impl Panel {
    pub fn refresh(&mut self, workspace: &Path) {
        self.repos = std::fs::read_dir(home_of(workspace))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join(".git").is_dir())
            .collect();
        self.repos.sort();
        let Some(dir) = self.repo.clone() else { return };
        self.status = wait(git::status(&dir)).map_err(|e| self.note = e).ok();
        self.branches = wait(git::branches(&dir)).unwrap_or_default();
        self.log = wait(git::log(&dir, 30, None)).unwrap_or_default();
        self.identified = Repository::discover(&dir).is_ok_and(|r| r.signature("author").is_ok());
    }

    fn open(&mut self, workspace: &Path, dir: PathBuf) {
        self.repo = Some(std::fs::canonicalize(&dir).unwrap_or(dir));
        self.note.clear();
        self.refresh(workspace);
    }

    fn create(&mut self, workspace: &Path) {
        let name = folder_name(&self.name);
        if name.is_empty() {
            self.note = "Type a folder name".into();
            return;
        }
        let dir = home_of(workspace).join(name);
        match Repository::init(&dir, false, "main") {
            Ok(_) => {
                self.name.clear();
                self.open(workspace, dir);
            }
            Err(e) => self.note = format!("{e:#}"),
        }
    }

    fn clone_url(&mut self, workspace: &Path) {
        let url = self.url.trim().to_string();
        let name = folder_name(&url);
        if name.is_empty() {
            self.note = "Paste a repository address".into();
            return;
        }
        let client = match client(workspace, &url) {
            Ok(c) => c,
            Err(e) => return self.note = e,
        };
        let dir = home_of(workspace).join(name);
        let auth = auth(&self.token);
        self.working = true;
        self.note = "Cloning…".into();
        background(move || {
            std::fs::create_dir_all(dir.parent().unwrap_or(&dir)).map_err(|e| e.to_string())?;
            wait(remote::clone(&client, &url, &dir, auth.as_ref(), None))?;
            Ok("Cloned".into())
        });
    }

    fn sync(&mut self, workspace: &Path, push: bool) {
        let Some(dir) = self.repo.clone() else { return };
        let prepared = Repository::discover(&dir).map_err(|e| format!("{e:#}")).and_then(|repo| {
            let url = remote::remote_url(&repo, "origin").map_err(|e| format!("{e:#}"))?;
            Ok((client(workspace, &url)?, repo))
        });
        let (client, repo) = match prepared {
            Ok(p) => p,
            Err(e) => return self.note = e,
        };
        let auth = auth(&self.token);
        self.working = true;
        self.note = if push { "Pushing…" } else { "Pulling…" }.into();
        background(move || {
            let branch = repo.branch().map_err(|e| format!("{e:#}"))?.ok_or("HEAD is detached")?;
            if push {
                wait(remote::push(&repo, &client, "origin", &branch, &branch, auth.as_ref(), false))?;
                return Ok("Pushed".into());
            }
            wait(remote::fetch(&repo, &client, "origin", auth.as_ref(), true))?;
            let Some(target) =
                repo.refs.resolve(&format!("refs/remotes/origin/{branch}")).map_err(|e| format!("{e:#}"))?
            else {
                return Ok("Nothing to pull".into());
            };
            ops::merge(&repo, target, &remote::pull_label("origin", &branch), true).map_err(|e| format!("{e:#}"))?;
            Ok("Pulled".into())
        });
    }

    fn act(&mut self, workspace: &Path, work: impl FnOnce(&Path) -> Result<String, String>) {
        let Some(dir) = self.repo.clone() else { return };
        self.note = work(&dir).unwrap_or_else(|e| e);
        self.refresh(workspace);
    }

    fn identify(&mut self, workspace: &Path) {
        let (name, email) = (self.author.trim().to_string(), self.email.trim().to_string());
        if name.is_empty() || email.is_empty() {
            self.note = "Fill in name and email".into();
            return;
        }
        self.act(workspace, |dir| {
            let repo = Repository::discover(dir).map_err(|e| format!("{e:#}"))?;
            let config = repo.common_dir.join("config");
            for (key, value) in [("user.name", &name), ("user.email", &email)] {
                git_lib::config::set(&config, key, Some(value)).map_err(|e| format!("{e:#}"))?;
            }
            Ok("Saved".into())
        });
    }
}

fn field(key: &str, value: &str, hint: &str, set: impl Fn(&mut State, String) + 'static) -> Element<State> {
    let look = InputLook {
        background: Some(Color::hex(COMPOSER)),
        text: Color::hex(TEXT),
        placeholder: Color::hex(TEXT3),
        border: Some(Color::hex(LINE)),
        focus: None,
        radius: 10.0,
    };
    input(key, value, set).placeholder(hint).look(look).text_size(14.0).grow().height(Length::Px(40.0)).into()
}

fn line(
    key: &str,
    value: &str,
    hint: &str,
    set: impl Fn(&mut State, String) + 'static,
    action: Div<State>,
) -> Div<State> {
    div().row().gap(8.0).align_items(Align::Center).child(field(key, value, hint, set)).child(action)
}

fn entry(key: &str, left: String, right: &str) -> Div<State> {
    div()
        .key(key)
        .row()
        .gap(10.0)
        .align_items(Align::Center)
        .padding(Edges::xy(12.0, 9.0))
        .radius(10.0)
        .background(Color::hex(SIDE))
        .hover_background(Color::hex(HOVER))
        .pointer()
        .child(div().column().grow().child(t(left, 13.5, TEXT, W::Book)))
        .child(tn(right, 12.0, TEXT3, W::Regular))
}

fn section(title: &str) -> Div<State> {
    div().column().margin(edges(14.0, 0.0, 0.0, 0.0)).child(t(title, 16.0, TEXT, W::Semi))
}

pub fn view(s: &State) -> Div<State> {
    let p = &s.git;
    let mut body = div().column().gap(8.0).width(Length::Fraction(1.0)).max_width(760.0);
    if !p.note.is_empty() {
        body = body.child(t(p.note.clone(), 13.0, TEXT2, W::Regular));
    }
    body = match &p.repo {
        None => start(p, body),
        Some(dir) => repository(p, dir, body),
    };
    div()
        .column()
        .align_items(Align::Center)
        .grow()
        .padding(edges(20.0, 16.0, 40.0, 16.0))
        .key("git:page")
        .scroll()
        .child(body.no_shrink())
}

fn start(p: &Panel, mut body: Div<State>) -> Div<State> {
    body = body
        .child(page_head("Git", "Repositories kept on this device."))
        .child(line(
            "git:url",
            &p.url,
            "https://github.com/owner/repo",
            |s: &mut State, v| s.git.url = v,
            button("git:clone", if p.working { "Working…" } else { "Clone" }, true).on_click(|s: &mut State| {
                if !s.git.working {
                    s.git.clone_url(&s.workspace);
                }
            }),
        ))
        .child(div().row().child(field(
            "git:token",
            &p.token,
            "Access token (private repositories)",
            |s: &mut State, v| s.git.token = v,
        )))
        .child(line(
            "git:name",
            &p.name,
            "New repository name",
            |s: &mut State, v| s.git.name = v,
            button("git:init", "Create", false).on_click(|s: &mut State| s.git.create(&s.workspace)),
        ));
    for dir in &p.repos {
        let name = dir.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let dir = dir.clone();
        body = body.child(
            entry(&format!("git:repo:{name}"), name.clone(), "Open")
                .on_click(move |s: &mut State| s.git.open(&s.workspace, dir.clone())),
        );
    }
    body
}

fn repository(p: &Panel, dir: &Path, mut body: Div<State>) -> Div<State> {
    let name = dir.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let branch = p.status.as_ref().and_then(|s| s.branch.clone()).unwrap_or_else(|| "detached".into());
    body = body
        .child(
            div()
                .row()
                .gap(8.0)
                .child(button("git:back", "All repositories", false).on_click(|s: &mut State| s.git.repo = None))
                .child(button("git:refresh", "Refresh", false).on_click(|s: &mut State| s.git.refresh(&s.workspace))),
        )
        .child(t(format!("{name} · {branch}"), 22.0, ACCENT, W::Heading))
        .child(section("Changes"));
    let files = p.status.as_ref().map_or(&[][..], |s| &s.files[..]);
    if files.is_empty() {
        body = body.child(t("Working tree clean", 13.0, TEXT3, W::Regular));
    }
    for f in files.iter().take(200) {
        let staged = f.staged != '.' && !f.untracked;
        let path = f.path.clone();
        let state = if staged { "staged · tap to unstage" } else { "tap to stage" };
        body = body.child(
            entry(
                &format!("git:file:{}", f.path),
                format!("{} {}", if staged { f.staged } else { f.changed }, f.path),
                state,
            )
            .on_click(move |s: &mut State| {
                let paths = vec![path.clone()];
                s.git.act(&s.workspace, |dir| {
                    wait(async { if staged { git::unstage(dir, &paths).await } else { git::stage(dir, &paths).await } })
                        .map(|_| String::new())
                });
            }),
        );
    }
    let unstaged: Vec<String> =
        files.iter().filter(|f| f.staged == '.' || f.untracked).map(|f| f.path.clone()).collect();
    if !unstaged.is_empty() {
        body = body.child(div().row().child(button("git:all", "Stage all", false).on_click(move |s: &mut State| {
            s.git.act(&s.workspace, |dir| wait(git::stage(dir, &unstaged)).map(|_| String::new()))
        })));
    }
    if !p.identified {
        body = body
            .child(section("Who are you?"))
            .child(div().row().child(field("git:author", &p.author, "Name", |s: &mut State, v| s.git.author = v)))
            .child(line(
                "git:email",
                &p.email,
                "Email",
                |s: &mut State, v| s.git.email = v,
                button("git:identify", "Save", false).on_click(|s: &mut State| s.git.identify(&s.workspace)),
            ));
    }
    body = body.child(line(
        "git:message",
        &p.message,
        "Commit message",
        |s: &mut State, v| s.git.message = v,
        button("git:commit", "Commit", true).on_click(|s: &mut State| {
            let message = s.git.message.clone();
            s.git.act(&s.workspace, |dir| wait(git::commit(dir, &message, false)).map(|_| "Committed".into()));
            if s.git.note == "Committed" {
                s.git.message.clear();
            }
        }),
    ));
    body = body
        .child(section("Remote"))
        .child(div().row().child(field("git:token2", &p.token, "Access token", |s: &mut State, v| s.git.token = v)))
        .child(
            div()
                .row()
                .gap(8.0)
                .child(button("git:pull", "Pull", false).on_click(|s: &mut State| {
                    if !s.git.working {
                        s.git.sync(&s.workspace, false);
                    }
                }))
                .child(button("git:push", "Push", false).on_click(|s: &mut State| {
                    if !s.git.working {
                        s.git.sync(&s.workspace, true);
                    }
                })),
        )
        .child(section("Branches"));
    for (other, current) in p.branches.iter().take(50) {
        let target = other.clone();
        body = body.child(
            entry(&format!("git:branch:{other}"), other.clone(), if *current { "current" } else { "switch" }).on_click(
                move |s: &mut State| {
                    s.git.act(&s.workspace, |dir| wait(git::switch(dir, &target, false)).map(|_| String::new()))
                },
            ),
        );
    }
    body = body.child(line(
        "git:newbranch",
        &p.branch,
        "New branch name",
        |s: &mut State, v| s.git.branch = v,
        button("git:create-branch", "Create", false).on_click(|s: &mut State| {
            let branch = s.git.branch.trim().to_string();
            s.git.act(&s.workspace, |dir| wait(git::switch(dir, &branch, true)).map(|_| String::new()));
            s.git.branch.clear();
        }),
    ));
    body = body.child(section("History"));
    for c in &p.log {
        body = body.child(entry(&format!("git:log:{}", c.id), c.subject.clone(), &c.id[..7.min(c.id.len())]));
    }
    body
}
