//! Tests of device connectors: Home Assistant changes are undone and unlocking always asks; texts and calls always ask
//! and reach only allowed numbers.

use cascade_cli::config::PermissionMode;
use cascade_cli::connectors::{self, Invocation, Request};
use cascade_cli::security::guard::Session;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn fake_home(calls: Arc<Mutex<Vec<(String, Value)>>>) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { return };
            let calls = calls.clone();
            tokio::spawn(async move {
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let read = stream.read(&mut chunk).await.unwrap_or(0);
                    if read == 0 {
                        break;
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
                            break;
                        }
                    }
                }
                let text = String::from_utf8_lossy(&buffer).to_string();
                let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
                let line = head.lines().next().unwrap_or("");
                let path = line.split(' ').nth(1).unwrap_or("").to_string();
                assert!(
                    head.contains("authorization: Bearer ha-token") || head.contains("Authorization: Bearer ha-token")
                );
                let reply = if path == "/api/states" {
                    json!([{ "entity_id": "light.kitchen", "state": "on", "attributes": { "friendly_name": "Kitchen", "brightness": 120 } }, { "entity_id": "lock.front", "state": "locked", "attributes": {} }])
                } else if path == "/api/states/light.kitchen" {
                    json!({ "entity_id": "light.kitchen", "state": "on", "attributes": { "brightness": 120, "friendly_name": "Kitchen" } })
                } else if path == "/api/states/lock.front" {
                    json!({ "entity_id": "lock.front", "state": "locked", "attributes": {} })
                } else {
                    calls.lock().unwrap().push((path.clone(), serde_json::from_str(body).unwrap_or(Value::Null)));
                    json!([])
                };
                let body = reply.to_string();
                let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
            });
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread")]
async fn home_assistant_changes_are_undone_and_unlocking_always_asks() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let port = fake_home(calls.clone()).await;
    connectors::configure(ws, "home_assistant", "url", &format!("http://127.0.0.1:{port}")).unwrap();
    connectors::configure(ws, "home_assistant", "token", "ha-token").unwrap();
    connectors::enable(ws, "home_assistant", &["states".into(), "turn_off".into(), "set".into(), "security".into()])
        .unwrap();
    let clean = Session::default();
    let invoke = |ability: &'static str, input: Value, mode: PermissionMode| {
        let clean = &clean;
        async move {
            connectors::invoke(Request {
                workspace: ws,
                actor: "assistant",
                connector: "home_assistant",
                ability,
                input,
                mode,
                session: clean,
            })
            .await
        }
    };

    let Invocation::Done { output, .. } =
        invoke("states", json!({ "domain": "light" }), PermissionMode::Manual).await.unwrap()
    else {
        panic!("reading devices runs")
    };
    assert_eq!(output["devices"].as_array().unwrap().len(), 1);

    assert!(matches!(
        invoke("turn_off", json!({ "entity_id": "light.kitchen" }), PermissionMode::AutoAcceptEdits).await.unwrap(),
        Invocation::NeedsApproval { .. }
    ));
    let outcome = invoke("turn_off", json!({ "entity_id": "light.kitchen" }), PermissionMode::Bypass).await.unwrap();
    let Invocation::Done { record, .. } = outcome else {
        panic!("a reversible light change runs in bypass mode: {}", serde_json::to_string(&outcome).unwrap())
    };
    assert_eq!(calls.lock().unwrap().last().unwrap().0, "/api/services/light/turn_off");
    connectors::undo(ws, &record).await.unwrap();
    let (path, body) = calls.lock().unwrap().last().unwrap().clone();
    assert_eq!(path, "/api/services/light/turn_on");
    assert_eq!(body["brightness"], 120);

    assert!(
        invoke("set", json!({ "entity_id": "lock.front", "service": "lock.unlock" }), PermissionMode::Bypass)
            .await
            .is_err()
            || matches!(
                invoke("set", json!({ "entity_id": "lock.front", "service": "lock.unlock" }), PermissionMode::Bypass)
                    .await
                    .unwrap(),
                Invocation::Refused { .. }
            )
    );
    let unlocked_before = calls.lock().unwrap().iter().any(|(p, _)| p.contains("unlock"));
    assert!(!unlocked_before);
    let asked =
        invoke("security", json!({ "entity_id": "lock.front", "service": "lock.unlock" }), PermissionMode::Bypass)
            .await
            .unwrap();
    assert!(matches!(asked, Invocation::NeedsApproval { .. }), "unlocking must ask even in bypass mode");
    assert!(!calls.lock().unwrap().iter().any(|(p, _)| p.contains("unlock")));
    assert!(
        invoke("set", json!({ "entity_id": "light.kitchen", "service": "shell_command.run" }), PermissionMode::Bypass)
            .await
            .map(|i| matches!(i, Invocation::Refused { .. }))
            .unwrap_or(true)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn texts_and_calls_always_ask_and_only_reach_allowed_numbers() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    connectors::configure(ws, "twilio", "account_sid", &format!("AC{}", "a".repeat(32))).unwrap();
    connectors::configure(ws, "twilio", "auth_token", "secret-token").unwrap();
    connectors::configure(ws, "twilio", "from", "+15550000000").unwrap();
    connectors::configure(ws, "twilio", "allowed_numbers", "+15551112222").unwrap();
    connectors::enable(ws, "twilio", &["text".into(), "call".into()]).unwrap();
    let clean = Session::default();
    let text = |to: &'static str| {
        let clean = &clean;
        async move {
            connectors::invoke(Request {
                workspace: ws,
                actor: "assistant",
                connector: "twilio",
                ability: "text",
                input: json!({ "to": to, "body": "hi" }),
                mode: PermissionMode::Bypass,
                session: clean,
            })
            .await
            .unwrap()
        }
    };
    let Invocation::NeedsApproval { approval, .. } = text("+15551112222").await else { panic!("texts always ask") };
    let Invocation::NeedsApproval { approval: other, .. } = text("+15559999999").await else {
        panic!("texts always ask")
    };
    let refused = connectors::approve(ws, &other, true).await;
    assert!(!matches!(refused, Ok(Invocation::Done { .. })), "a number outside the allowlist is never contacted");
    assert!(format!("{:?}", refused).contains("allowed numbers"));
    assert!(connectors::approve(ws, &approval, false).await.is_ok());
}
