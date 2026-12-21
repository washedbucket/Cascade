//! Cascade Search: SE served inside the app through its own scheme, opened in a window whose links leave through the
//! browser.

use cascade_cli::network::http;
use cascade_cli::se::server::{Config, Server};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, OnceLock};
use tauri::http::{Request, Response};
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, UriSchemeResponder, Url, WebviewUrl, WebviewWindowBuilder};

pub const SCHEME: &str = "se";
const LABEL: &str = "se";
const MAX_BODY: usize = 64 * 1024;

static SERVER: OnceLock<Result<Arc<Server>, String>> = OnceLock::new();

fn server(app: &AppHandle) -> Result<Arc<Server>, String> {
    SERVER
        .get_or_init(|| {
            let data = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("se");
            let server = Server::new(Config {
                data: data.clone(),
                secure_cookies: false,
                access_token: None,
                ..Config::default()
            })
            .map_err(|e| format!("{e:#}"))?;
            if data.join(".cascade").join("se").join("lists").is_dir() {
                cascade_cli::se::lists::warm(&data);
            } else {
                tauri::async_runtime::spawn(async move {
                    let _ = cascade_cli::se::server::update_lists(&data).await;
                });
            }
            Ok(server)
        })
        .clone()
}

fn home() -> Url {
    let raw = if cfg!(any(windows, target_os = "android")) {
        format!("http://{SCHEME}.localhost/")
    } else {
        format!("{SCHEME}://localhost/")
    };
    Url::parse(&raw).expect("the search address is valid")
}

fn ours(url: &Url) -> bool {
    url.scheme() == SCHEME || (url.scheme() == "http" && url.host_str() == Some(&format!("{SCHEME}.localhost")))
}

fn answer(status: u16, content_type: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder().status(status).header("content-type", content_type).body(body).unwrap_or_default()
}

pub fn protocol(app: AppHandle, webview: &str, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    if webview != LABEL {
        responder.respond(answer(404, "text/plain; charset=utf-8", Vec::new()));
        return;
    }
    tauri::async_runtime::spawn(async move {
        let response = match serve(&app, request).await {
            Ok(response) => response,
            Err(error) => answer(400, "text/plain; charset=utf-8", error.into_bytes()),
        };
        responder.respond(response);
    });
}

async fn serve(app: &AppHandle, request: Request<Vec<u8>>) -> Result<Response<Vec<u8>>, String> {
    let server = server(app)?;
    let head_only = request.method() == "HEAD";
    let target = request.uri().path_and_query().map(|p| p.as_str().to_string()).unwrap_or_else(|| "/".into());
    let headers: Vec<(String, String)> = request
        .headers()
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str().to_string(), v.to_string())))
        .collect();
    let (parts, body) = request.into_parts();
    let parsed = http::from_parts(
        parts.method.as_str(),
        &target,
        headers.iter().map(|(k, v)| (k.as_str(), v.as_str())),
        body,
        MAX_BODY,
    )
    .map_err(|e| format!("{e:#}"))?;
    let reply = match tokio::time::timeout(
        std::time::Duration::from_secs(45),
        server.handle(parsed, IpAddr::V4(Ipv4Addr::LOCALHOST)),
    )
    .await
    {
        Ok(reply) => reply,
        Err(_) => http::Response::text(502, "the search took too long"),
    };
    let mut builder = Response::builder().status(reply.status);
    for (name, value) in reply.headers() {
        builder = builder.header(name, value);
    }
    let html =
        reply.headers().iter().any(|(k, v)| k.eq_ignore_ascii_case("content-type") && v.starts_with("text/html"));
    let mut body = reply.body;
    if html {
        body.extend_from_slice(TITLE_BAR.as_bytes());
    }
    builder.body(if head_only { Vec::new() } else { body }).map_err(|e| e.to_string())
}

/// The search window has no system frame: this bar drags it and holds the window buttons, drawn like the main window's
/// (frame.js), in the page's own black and white.
const TITLE_BAR: &str = r#"<style>body{padding-top:40px}.cz-tb{position:fixed;top:0;left:0;right:0;height:40px;display:flex;align-items:center;gap:10px;padding-left:14px;background:var(--bg);border-bottom:1px solid var(--line);z-index:100;font-size:12.5px;color:var(--muted);user-select:none}.cz-tb .g{flex:1;height:100%}.cz-tb button{width:34px;height:32px;margin-right:2px;border-radius:8px;border:0;background:none;color:var(--muted);display:grid;place-items:center;cursor:default}.cz-tb button:hover{background:var(--soft);color:var(--fg)}.cz-tb button.x:hover{background:#e81123;color:#fff}.top{top:40px}</style><script>(()=>{const T=window.__TAURI__;if(!T||!T.window)return;const w=T.window.getCurrentWindow();if(/Mac/.test(navigator.platform||navigator.userAgent)){const m=document.createElement("div");m.className="cz-tb";m.style.paddingLeft="78px";m.setAttribute("data-tauri-drag-region","");m.innerHTML="<span data-tauri-drag-region>Cascade Search</span><span class=g data-tauri-drag-region></span>";document.body.prepend(m);return}const s=d=>'<svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1">'+d+'</svg>';const b=document.createElement("div");b.className="cz-tb";b.setAttribute("data-tauri-drag-region","");b.innerHTML='<span data-tauri-drag-region>Cascade Search</span><span class="g" data-tauri-drag-region></span><button title="Minimize">'+s('<path d="M0 5h10"/>')+'</button><button title="Maximize">'+s('<rect x=".5" y=".5" width="9" height="9"/>')+'</button><button class="x" title="Close">'+s('<path d="M0 0l10 10M10 0L0 10"/>')+'</button>';const[mi,ma,cl]=b.querySelectorAll("button");mi.onclick=()=>w.minimize();ma.onclick=()=>w.toggleMaximize();cl.onclick=()=>w.close();document.body.prepend(b)})()</script>"#;

#[tauri::command(rename_all = "snake_case")]
pub async fn search_open(app: AppHandle) -> Result<(), String> {
    server(&app)?;
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.show();
        let _ = window.set_focus();
        return Ok(());
    }
    let start = home();
    let url = if start.scheme() == SCHEME { WebviewUrl::CustomProtocol(start) } else { WebviewUrl::External(start) };
    let navigation_app = app.clone();
    let popup_app = app.clone();
    WebviewWindowBuilder::new(&app, LABEL, url)
        .title("Cascade Search")
        .inner_size(1100.0, 800.0)
        // Cascade's own title bar (TITLE_BAR below) instead of the system's, like the main window.
        .decorations(false)
        .on_navigation(move |url| {
            if ours(url) {
                return true;
            }
            let _ = crate::browser::open_url(&navigation_app, url.as_str(), true, false);
            false
        })
        .on_new_window(move |url, _| {
            if !ours(&url) {
                let _ = crate::browser::open_url(&popup_app, url.as_str(), true, false);
            }
            NewWindowResponse::Deny
        })
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}
