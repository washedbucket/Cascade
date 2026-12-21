//! The desktop app's browser windows: opening pages through the filtering proxy, the docked browser beside the chat,
//! downloads, and notices sent to the interface.

use cascade_cli::browser::{self, Decision, Initiator, Options};
use cascade_cli::se::filters::Resource;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Emitter, Manager, Url, WebviewUrl, WebviewWindowBuilder};

pub const BROWSER_EVENT: &str = "toolkit://browser";
pub const DOCK_EVENT: &str = "dock://page";

#[derive(Debug, Clone, Serialize)]
struct Page {
    label: String,
    url: String,
    loading: bool,
}
const DOWNLOAD_LIMIT: u64 = 4 << 30;

static NEXT: AtomicU64 = AtomicU64::new(1);
static PROXY: std::sync::OnceLock<Result<Url, String>> = std::sync::OnceLock::new();

fn proxy(workspace: &Path) -> Result<Url, String> {
    PROXY
        .get_or_init(|| {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0))
                .map_err(|e| format!("the browser filter could not start: {e}"))?;
            listener.set_nonblocking(true).map_err(|e| e.to_string())?;
            let port = listener.local_addr().map_err(|e| e.to_string())?.port();
            let workspace = workspace.to_path_buf();
            tauri::async_runtime::spawn(async move {
                if let Ok(listener) = tokio::net::TcpListener::from_std(listener) {
                    cascade_cli::browser_proxy::serve(workspace, listener, cascade_cli::browser_proxy::Gate::Browser)
                        .await;
                }
            });
            Url::parse(&format!("http://127.0.0.1:{port}")).map_err(|e| e.to_string())
        })
        .clone()
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Notice {
    Blocked { window: String, url: String, reason: String },
    DownloadHeld { window: String, url: String, name: String, warnings: Vec<String> },
    DownloadSaved { window: String, path: PathBuf },
    DownloadRemoved { window: String, name: String, reason: String },
    Verification { window: String, url: String, check: String },
}

#[derive(Debug, Deserialize)]
pub struct OpenRequest {
    url: String,
    #[serde(default)]
    private: Option<bool>,
    #[serde(default)]
    local_pages: Option<bool>,
}

fn workspace() -> Result<PathBuf, String> {
    crate::turns::workspace().map_err(|e| format!("{e:#}"))
}

fn notify(app: &AppHandle, notice: Notice) {
    let _ = app.emit(BROWSER_EVENT, notice);
}

fn options(workspace: &Path, local_pages: bool) -> Options {
    let mut options = Options::for_workspace(workspace);
    options.local_pages = local_pages;
    options
}

fn resolve(
    workspace: &Path,
    url: &str,
    source: Option<&str>,
    kind: Resource,
    local_pages: bool,
) -> Result<String, String> {
    resolve_as(workspace, url, source, kind, local_pages, Initiator::User)
}

pub fn resolve_as(
    workspace: &Path,
    url: &str,
    source: Option<&str>,
    kind: Resource,
    local_pages: bool,
    initiator: Initiator,
) -> Result<String, String> {
    match browser::decide(workspace, url, source, kind, initiator, options(workspace, local_pages)) {
        Decision::Allow => Ok(url.to_string()),
        Decision::Upgrade { url } => Ok(url),
        Decision::Block { reason } => Err(reason),
    }
}

fn downloads(app: &AppHandle) -> PathBuf {
    app.path().download_dir().unwrap_or_else(|_| std::env::temp_dir()).join("Cascade")
}

fn suggested_name(url: &Url, destination: &Path) -> String {
    destination
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .or_else(|| url.path_segments().and_then(|mut s| s.next_back()).map(str::to_string))
        .unwrap_or_else(|| "download".into())
}

fn head_of(path: &Path) -> Vec<u8> {
    use std::io::Read;
    let mut head = vec![0u8; 4096];
    let read = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    head.truncate(read);
    head
}

#[tauri::command(rename_all = "snake_case")]
pub async fn browser_open(app: AppHandle, request: OpenRequest) -> Result<String, String> {
    open_url(&app, &request.url, request.private.unwrap_or(true), request.local_pages.unwrap_or(false))
}

pub fn open_url(app: &AppHandle, url: &str, private: bool, local_pages: bool) -> Result<String, String> {
    let workspace = workspace()?;
    if cascade_cli::features::enabled(&workspace, "browser.blocker") {
        cascade_cli::se::lists::warm(&workspace);
    }
    let start = resolve(&workspace, url, None, Resource::Document, local_pages)?;
    let start = Url::parse(&start).map_err(|e| e.to_string())?;
    let label = format!("browse-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    build(
        app,
        workspace,
        Window {
            label: label.clone(),
            title: "Cascade Browser",
            start,
            private,
            local_pages,
            initiator: Initiator::User,
        },
    )?;
    Ok(label)
}

pub struct Window {
    pub label: String,
    pub title: &'static str,
    pub start: Url,
    pub private: bool,
    pub local_pages: bool,
    pub initiator: Initiator,
}

macro_rules! guarded {
    ($builder:expr, $app:expr, $workspace:expr, $label:expr, $private:expr, $local_pages:expr, $initiator:expr) => {{
    let (app, workspace, label, private, local_pages, initiator): (&AppHandle, PathBuf, String, bool, bool, Initiator) = ($app, $workspace, $label, $private, $local_pages, $initiator);
    let assistant = initiator == Initiator::Assistant;
    let navigation_workspace = workspace.clone();
    let navigation_app = app.clone();
    let navigation_label = label.clone();
    let popup_workspace = workspace.clone();
    let popup_app = app.clone();
    let popup_label = label.clone();
    let download_workspace = workspace.clone();
    let download_app = app.clone();
    let download_label = label.clone();
    let load_workspace = workspace.clone();
    let shield_block = crate::shield::blocker(workspace.clone());
    let shield_cosmetic = crate::shield::cosmetic(workspace.clone());
    let proxy = proxy(&workspace)?;
    let profile = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join(if private { "browser-private" } else { "browser" });
    let page_app = app.clone();
    let page_label = label.clone();
    let history_app = app.clone();
    // The user's own windows (not the assistant's, not private ones) get the wallet's window.ethereum.
    let wallet_script = if assistant || private { "" } else { crate::wallet::PROVIDER };
    // Windows: WebView2 loads the extensions added in the browser's Extensions sheet; private tabs run without them.
    let with_extensions = {
        let builder = $builder;
        #[cfg(windows)]
        let builder = if private {
            builder
        } else {
            let store = crate::webext::store();
            let _ = std::fs::create_dir_all(&store);
            builder.browser_extensions_enabled(true).extensions_path(store)
        };
        builder
    };
    with_extensions
        .initialization_script(wallet_script)
        // The page shield's script (element hiding, fingerprint noise) in every frame, before the page's own.
        //
        // Note:
        //
        // A browser docked inside the main window needs several webviews in one window, which phones do not have.
        //
        // `build` opens a frameless `frame-<label>` window with `winbar.html` and puts the guarded page in a child webview named `<label>`; `frame_fit` resizes that child.
        .initialization_script_for_all_frames(cascade_cli::browser_shield::script_for(&workspace))
        .proxy_url(proxy)
        .data_directory(profile)
        .incognito(private)
        .shield(shield_block, shield_cosmetic)
        .devtools(browser::devtools_allowed(&workspace))
        .on_navigation(move |url| match browser::decide(&navigation_workspace, url.as_str(), None, Resource::Document, initiator, options(&navigation_workspace, local_pages)) {
            Decision::Allow => true,
            Decision::Upgrade { url: secure } => {
                if let (Some(window), Ok(secure)) = (navigation_app.get_webview(&navigation_label), Url::parse(&secure)) {
                    let _ = window.navigate(secure);
                }
                false
            }
            Decision::Block { reason } => {
                notify(&navigation_app, Notice::Blocked { window: navigation_label.clone(), url: url.to_string(), reason });
                false
            }
        })
        .on_new_window(move |url, _| {
            match resolve_as(&popup_workspace, url.as_str(), None, Resource::Document, local_pages, initiator) {
                Ok(target) => {
                    if let (Some(window), Ok(target)) = (popup_app.get_webview(&popup_label), Url::parse(&target)) {
                        let _ = window.navigate(target);
                    }
                }
                Err(reason) => notify(&popup_app, Notice::Blocked { window: popup_label.clone(), url: url.to_string(), reason }),
            }
            NewWindowResponse::Deny
        })
        .on_download(move |_, event| match event {
            DownloadEvent::Requested { url, destination } => {
                if assistant {
                    notify(&download_app, Notice::Blocked { window: download_label.clone(), url: url.to_string(), reason: "the assistant's browser does not download files".into() });
                    return false;
                }
                if let Err(reason) = resolve(&download_workspace, url.as_str(), None, Resource::Other, local_pages) {
                    notify(&download_app, Notice::Blocked { window: download_label.clone(), url: url.to_string(), reason });
                    return false;
                }
                let name = suggested_name(&url, destination);
                let plan = browser::plan_download(&downloads(&download_app), &name, &[], None);
                if plan.needs_confirmation {
                    notify(&download_app, Notice::DownloadHeld { window: download_label.clone(), url: url.to_string(), name: plan.name, warnings: plan.warnings });
                    return false;
                }
                let _ = std::fs::create_dir_all(downloads(&download_app));
                *destination = plan.path;
                true
            }
            DownloadEvent::Finished { url, path, success } => {
                if let (true, Some(path)) = (success, path) {
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let checked = browser::plan_download(&downloads(&download_app), &name, &head_of(&path), None);
                    if checked.needs_confirmation {
                        let _ = std::fs::remove_file(&path);
                        notify(&download_app, Notice::DownloadRemoved { window: download_label.clone(), name, reason: checked.warnings.join("; ") });
                    } else {
                        browser::mark_downloaded(&path, Some(url.as_str()));
                        notify(&download_app, Notice::DownloadSaved { window: download_label.clone(), path });
                    }
                }
                true
            }
            _ => true,
        })
        .on_page_load(move |window, payload| {
            let _ = page_app.emit(DOCK_EVENT, Page { label: page_label.clone(), url: payload.url().to_string(), loading: payload.event() != PageLoadEvent::Finished });
            if payload.event() != PageLoadEvent::Finished {
                return;
            }
            crate::web::page_loaded(&history_app, window.label(), payload.url().as_str(), private);
            let css = browser::cosmetic_css(&load_workspace, payload.url().as_str());
            if css.is_empty() {
                return;
            }
            let Ok(literal) = serde_json::to_string(&css) else { return };
            let _ = window.eval(format!("(()=>{{const s=document.createElement('style');s.textContent={literal};(document.head||document.documentElement).appendChild(s);}})()"));
        })
    }};
}

const BAR: f64 = 36.0;

pub fn build(app: &AppHandle, workspace: PathBuf, spec: Window) -> Result<(), String> {
    let Window { label, title, start, private, local_pages, initiator } = spec;
    #[cfg(mobile)]
    {
        let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(start)).title(title);
        guarded!(builder, app, workspace, label.clone(), private, local_pages, initiator)
            .build()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(desktop)]
    {
        let frame = WebviewWindowBuilder::new(app, format!("frame-{label}"), WebviewUrl::App("winbar.html".into()))
            .title(title)
            .inner_size(1200.0, 820.0)
            .decorations(false)
            .build()
            .map_err(|e| e.to_string())?;
        let builder = tauri::webview::WebviewBuilder::new(&label, WebviewUrl::External(start));
        let builder = guarded!(builder, app, workspace, label.clone(), private, local_pages, initiator);
        frame
            .add_child(builder, tauri::LogicalPosition::new(0.0, BAR), tauri::LogicalSize::new(1200.0, 820.0 - BAR))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn frame_fit(app: AppHandle, label: String, width: f64, height: f64) -> Result<(), String> {
    let page = app.get_webview(&label).ok_or("that window is closed")?;
    page.set_size(tauri::LogicalSize::new(width.max(1.0), (height - BAR).max(1.0))).map_err(|e| e.to_string())
}

pub fn dock(
    app: &AppHandle,
    workspace: PathBuf,
    label: &str,
    start: Url,
    private: bool,
    initiator: Initiator,
) -> Result<tauri::Webview, String> {
    #[cfg(mobile)]
    {
        let _ = (app, workspace, label, start, private, initiator);
        return Err("the docked browser needs the desktop app".into());
    }
    #[cfg(desktop)]
    let main = app.get_window("main").ok_or("the main window is not open")?;
    #[cfg(desktop)]
    let builder = tauri::webview::WebviewBuilder::new(label, WebviewUrl::External(start));
    #[cfg(desktop)]
    {
        let builder = guarded!(builder, app, workspace, label.to_string(), private, false, initiator);
        let webview = main
            .add_child(builder, tauri::LogicalPosition::new(0.0, 0.0), tauri::LogicalSize::new(1.0, 1.0))
            .map_err(|e| e.to_string())?;
        let _ = webview.hide();
        Ok(webview)
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn browser_download(
    app: AppHandle,
    url: String,
    name: String,
    confirmed: bool,
) -> Result<browser::Saved, String> {
    let workspace = workspace()?;
    let target = resolve(&workspace, &url, None, Resource::Other, false)?;
    if !target.starts_with("https://") {
        return Err("downloads are fetched over HTTPS only".into());
    }
    let response = cascade_cli::network::client(cascade_cli::network::Destination::Public)
        .get(target.as_str())
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("the site answered {}", response.status()));
    }
    let content_type = response.headers().get("content-type").and_then(|v| v.to_str().ok()).map(str::to_string);
    let mut response = response;
    let first = response.chunk().await.map_err(|e| e.to_string())?.unwrap_or_default();
    let plan = browser::plan_download(&downloads(&app), &name, &first, content_type.as_deref());
    let mut download = browser::Download::start(&plan, confirmed, DOWNLOAD_LIMIT).map_err(|e| format!("{e:#}"))?;
    download.write(&first).map_err(|e| format!("{e:#}"))?;
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        download.write(&chunk).map_err(|e| format!("{e:#}"))?;
    }
    download.finish(Some(&target)).map_err(|e| format!("{e:#}"))
}
