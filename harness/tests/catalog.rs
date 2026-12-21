//! Tests of the connector catalog: presets are valid and unique, Microsoft 365 mail always asks, and legacy SSE MCP
//! servers work.

use cascade_cli::config::PermissionMode;
use cascade_cli::connectors::{self, Invocation, Request, mcp};
use cascade_cli::security::guard::Session;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

#[test]
fn every_preset_is_valid_and_unique() {
    let presets = mcp::presets();
    assert!(presets.len() >= 55);
    let ids: HashSet<&str> = presets.iter().map(|p| p.id).collect();
    assert_eq!(ids.len(), presets.len());
    for preset in presets {
        assert!(matches!(preset.auth, "oauth" | "none" | "token"), "{}", preset.id);
        if !preset.url.is_empty() {
            let url = netwrd::compat::Url::parse(preset.url).unwrap();
            assert_eq!(url.scheme(), "https", "{}", preset.id);
        }
    }
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    let slack = mcp::add_preset(ws, "slack-mcp", None).unwrap();
    assert!(matches!(slack.transport, mcp::Transport::Http { auth: mcp::Auth::Oauth, .. }));
    assert!(mcp::add_preset(ws, "snowflake", None).is_err(), "account-specific servers need their address");
    mcp::add_preset(ws, "snowflake", Some("https://example.snowflakecomputing.com/api/v2/mcp")).unwrap();
    assert!(mcp::add_preset(ws, "nope", None).is_err());
    let manifest = connectors::find(ws, "slack-mcp").unwrap().manifest();
    assert!(manifest.settings.iter().any(|s| s.name == "oauth_client_id" && !s.secret));
    assert!(manifest.settings.iter().any(|s| s.name == "oauth_client_secret" && s.secret));
}

#[tokio::test(flavor = "multi_thread")]
async fn microsoft_365_mail_always_asks_and_needs_your_app() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    let manifest = connectors::find(ws, "microsoft365").unwrap().manifest();
    assert!(manifest.abilities.iter().any(|a| a.id == "teams_search"));
    connectors::enable(ws, "microsoft365", &["mail_send".into(), "mail_search".into()]).unwrap();
    let clean = Session::default();
    let sent = connectors::invoke(Request {
        workspace: ws,
        actor: "assistant",
        connector: "microsoft365",
        ability: "mail_send",
        input: json!({ "to": "a@example.com", "subject": "hi", "body": "hello" }),
        mode: PermissionMode::Bypass,
        session: &clean,
    })
    .await
    .unwrap();
    assert!(matches!(sent, Invocation::NeedsApproval { .. }), "sending mail asks even in bypass mode");
    let search = connectors::invoke(Request {
        workspace: ws,
        actor: "assistant",
        connector: "microsoft365",
        ability: "mail_search",
        input: json!({ "query": "invoice" }),
        mode: PermissionMode::Bypass,
        session: &clean,
    })
    .await;
    let text = format!("{search:?}");
    assert!(text.contains("not signed in") || text.contains("connect"), "{text}");
    let signed = connectors::oauth::authorize(ws, "microsoft365", |_| panic!("no browser without an app id")).await;
    assert!(format!("{signed:?}").contains("oauth_client_id"));
}

async fn legacy_server(calls: Arc<Mutex<Vec<String>>>) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let current: Arc<Mutex<Option<mpsc::Sender<String>>>> = Arc::new(Mutex::new(None));
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { return };
            let current = current.clone();
            let calls = calls.clone();
            tokio::spawn(async move {
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 4096];
                let (head, body) = loop {
                    let read = stream.read(&mut chunk).await.unwrap_or(0);
                    if read == 0 {
                        return;
                    }
                    buffer.extend_from_slice(&chunk[..read]);
                    if let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buffer[..end]).to_string();
                        let length: usize = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if buffer.len() >= end + 4 + length {
                            break (head, String::from_utf8_lossy(&buffer[end + 4..end + 4 + length]).to_string());
                        }
                    }
                };
                if head.starts_with("GET /sse") {
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\n\r\nevent: endpoint\ndata: /messages?session=1\n\n").await;
                    let (sender, mut receiver) = mpsc::channel::<String>(16);
                    *current.lock().unwrap() = Some(sender);
                    while let Some(message) = receiver.recv().await {
                        if stream.write_all(format!("event: message\ndata: {message}\n\n").as_bytes()).await.is_err() {
                            return;
                        }
                    }
                    return;
                }
                let _ =
                    stream.write_all(b"HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").await;
                let message: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                let method = message.get("method").and_then(Value::as_str).unwrap_or("").to_string();
                calls.lock().unwrap().push(method.clone());
                let Some(id) = message.get("id").cloned() else { return };
                let result = match method.as_str() {
                    "initialize" => {
                        json!({ "protocolVersion": "2024-11-05", "capabilities": { "tools": {} }, "serverInfo": { "name": "legacy", "version": "1" } })
                    }
                    "tools/list" => {
                        json!({ "tools": [{ "name": "echo", "description": "Echo text", "inputSchema": { "type": "object" }, "annotations": { "readOnlyHint": true } }] })
                    }
                    "tools/call" => {
                        json!({ "content": [{ "type": "text", "text": format!("echo {}", message.pointer("/params/arguments/text").and_then(Value::as_str).unwrap_or("")) }] })
                    }
                    _ => json!({}),
                };
                let sender = current.lock().unwrap().clone();
                let Some(sender) = sender else { return };
                let _ = sender.send(json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()).await;
            });
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread")]
async fn legacy_sse_servers_work() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let port = legacy_server(calls.clone()).await;
    mcp::add(
        ws,
        "legacy",
        "Legacy",
        "",
        mcp::Transport::Http { url: format!("http://127.0.0.1:{port}/sse"), auth: mcp::Auth::None },
    )
    .unwrap();
    let server = mcp::refresh(ws, "legacy").await.unwrap();
    assert_eq!(server.tools[0].name, "echo");
    connectors::enable(ws, "legacy", &["echo".into()]).unwrap();
    let clean = Session::default();
    let outcome = connectors::invoke(Request {
        workspace: ws,
        actor: "assistant",
        connector: "legacy",
        ability: "echo",
        input: json!({ "text": "hi" }),
        mode: PermissionMode::Bypass,
        session: &clean,
    })
    .await
    .unwrap();
    let Invocation::Done { output, .. } = outcome else { panic!("a read-only tool runs: {outcome:?}") };
    assert!(output["text"].as_str().unwrap().contains("echo hi"));
    assert!(calls.lock().unwrap().contains(&"notifications/initialized".to_string()));
}
