//! The crypto wallet in Cascade's browser windows: pages get an EIP-1193 `window.ethereum` (injected before any
//! page script) that talks to the app over the `cascadewallet` scheme, so no app command is ever exposed to a web
//! page. The site's origin comes from the window's real address, not from anything the page says. Every signature
//! or transaction waits in a queue until the user approves it in the main window; keys stay sealed in the vault.

use serde_json::{Value, json};
use tauri::http::{Request, Response};
use tauri::{AppHandle, Emitter, Manager, UriSchemeResponder};

pub const SCHEME: &str = "cascadewallet";
const EVENT: &str = "cascade://wallet";
const MAX_BODY: usize = 256 * 1024;

/// The provider pages see. It posts each call to the wallet scheme and resolves with the app's answer.
pub const PROVIDER: &str = r#"(() => {
  if (window.ethereum || window.top !== window) return;
  const base = /Windows|Android/.test(navigator.userAgent) ? "http://cascadewallet.localhost/" : "cascadewallet://localhost/";
  const listeners = {};
  const emit = (name, value) => (listeners[name] || []).forEach(f => { try { f(value); } catch (_) {} });
  async function request({ method, params } = {}) {
    if (typeof method !== "string") throw Object.assign(new Error("method must be a string"), { code: -32600 });
    const reply = await fetch(base + "request", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ method, params: params ?? [] }) });
    const data = await reply.json();
    if (data.error) throw Object.assign(new Error(data.error), { code: data.code || 4001 });
    if (method === "eth_requestAccounts") emit("accountsChanged", data.result);
    if (method === "wallet_switchEthereumChain") emit("chainChanged", (params && params[0] && params[0].chainId) || "0x1");
    return data.result;
  }
  window.ethereum = {
    isCascade: true,
    request,
    on(name, f) { (listeners[name] = listeners[name] || []).push(f); return this; },
    removeListener(name, f) { listeners[name] = (listeners[name] || []).filter(g => g !== f); return this; },
    enable() { return request({ method: "eth_requestAccounts" }); },
  };
  window.dispatchEvent(new Event("ethereum#initialized"));
})();"#;

fn answer(status: u16, origin: &str, body: Value) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .header("access-control-allow-origin", if origin.is_empty() { "null" } else { origin })
        .header("access-control-allow-methods", "POST, OPTIONS")
        .header("access-control-allow-headers", "content-type")
        .body(serde_json::to_vec(&body).unwrap_or_default())
        .unwrap_or_default()
}

/// The origin of the page in browser window `label`, read from the window itself.
fn origin_of(app: &AppHandle, label: &str) -> Option<String> {
    let url = app.get_webview(label)?.url().ok()?;
    matches!(url.scheme(), "https" | "http").then(|| url.origin().ascii_serialization())
}

pub fn protocol(app: AppHandle, webview: &str, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    // Only the user's own browser windows get a wallet; the assistant's windows and the app's pages do not.
    let label = webview.rsplit('/').next().unwrap_or(webview).to_string();
    let Some(origin) = (label.starts_with("browse-")).then(|| origin_of(&app, &label)).flatten() else {
        responder.respond(answer(403, "", json!({ "error": "this window has no wallet", "code": 4100 })));
        return;
    };
    if request.method() == "OPTIONS" {
        responder.respond(answer(204, &origin, Value::Null));
        return;
    }
    if request.body().len() > MAX_BODY {
        responder.respond(answer(413, &origin, json!({ "error": "the request is too large", "code": -32600 })));
        return;
    }
    let body: Value = serde_json::from_slice(request.body()).unwrap_or(Value::Null);
    let method = body["method"].as_str().unwrap_or_default().to_string();
    let params = serde_json::to_string(&body["params"]).unwrap_or_else(|_| "[]".into());
    std::thread::spawn(move || {
        let Ok(workspace) = crate::turns::workspace() else {
            responder.respond(answer(500, &origin, json!({ "error": "no workspace", "code": -32603 })));
            return;
        };
        let reply = match method.as_str() {
            "eth_accounts" => Ok(json!(cascade_cli::wallet::accounts_for(&workspace, &origin)).to_string()),
            "eth_chainId" => Ok(json!(cascade_cli::wallet::chain(&workspace)).to_string()),
            "net_version" => Ok(json!(
                u64::from_str_radix(cascade_cli::wallet::chain(&workspace).trim_start_matches("0x"), 16)
                    .unwrap_or(1)
                    .to_string()
            )
            .to_string()),
            _ => {
                // Tell the main window a request is waiting (it lists them with wallet_pending).
                let notify = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    let _ = notify.emit(EVENT, "pending");
                });
                cascade_cli::wallet::handle(&workspace, &origin, &method, &params)
            }
        };
        let _ = app.emit(EVENT, "settled");
        responder.respond(match reply {
            Ok(result) => {
                answer(200, &origin, json!({ "result": serde_json::from_str::<Value>(&result).unwrap_or(Value::Null) }))
            }
            Err(error) => answer(200, &origin, json!({ "error": error, "code": 4001 })),
        });
    });
}

fn workspace() -> Result<std::path::PathBuf, String> {
    crate::turns::workspace().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn wallet_summary() -> Result<cascade_cli::wallet::Summary, String> {
    cascade_cli::wallet::summary(&workspace()?).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn wallet_create(name: String) -> Result<String, String> {
    cascade_cli::wallet::create(&workspace()?, &name).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn wallet_import(name: String, key: String) -> Result<String, String> {
    cascade_cli::wallet::import(&workspace()?, &name, &key).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn wallet_remove(address: String) -> Result<(), String> {
    cascade_cli::wallet::remove(&workspace()?, &address).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn wallet_set_chain(chain: String, rpc: Option<String>) -> Result<(), String> {
    cascade_cli::wallet::set_chain(&workspace()?, &chain, rpc.as_deref()).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn wallet_disconnect(origin: String) -> Result<(), String> {
    cascade_cli::wallet::disconnect(&workspace()?, &origin).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn wallet_pending() -> Vec<cascade_cli::wallet::Pending> {
    cascade_cli::wallet::pending()
}

#[tauri::command]
pub fn wallet_decide(id: u64, approve: bool, account: Option<String>) -> Result<(), String> {
    cascade_cli::wallet::decide(id, approve, account).map_err(|e| format!("{e:#}"))
}

/// lwlaf:begin
/// This module's commands on LwLaF, called the same way the frontend calls them through Tauri.
///
/// Note:
///
/// lwlaf:end
pub(crate) fn lwlaf_commands(builder: lwlaf::Builder) -> lwlaf::Builder {
    use crate::host;
    builder
        .command("wallet_summary", |_args, _app| host::reply(wallet_summary()))
        .command("wallet_create", |args, _app| host::reply(wallet_create(host::arg::<String>(&args, "name")?)))
        .command("wallet_import", |args, _app| {
            host::reply(wallet_import(host::arg::<String>(&args, "name")?, host::arg::<String>(&args, "key")?))
        })
        .command("wallet_remove", |args, _app| host::reply(wallet_remove(host::arg::<String>(&args, "address")?)))
        .command("wallet_set_chain", |args, _app| {
            host::reply(wallet_set_chain(
                host::arg::<String>(&args, "chain")?,
                host::arg::<Option<String>>(&args, "rpc")?,
            ))
        })
        .command("wallet_disconnect", |args, _app| {
            host::reply(wallet_disconnect(host::arg::<String>(&args, "origin")?))
        })
        .command("wallet_pending", |_args, _app| host::json(wallet_pending()))
        .command("wallet_decide", |args, _app| {
            host::reply(wallet_decide(
                host::arg::<u64>(&args, "id")?,
                host::arg::<bool>(&args, "approve")?,
                host::arg::<Option<String>>(&args, "account")?,
            ))
        })
}
