//! Tests of the API gateway: keys need the switch and the right host, new apps are approved on the desktop, it listens
//! on loopback, and billing uses your prices.

use cascade_cli::gateway::{self, Gateway, Limits, Pending, Scopes};
use cascade_cli::network::http::{Request, parse_head};
use std::sync::{Arc, Mutex};

fn request(method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Request {
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:8686");
    for (name, value) in headers {
        head.push_str(&format!("\r\n{name}: {value}"));
    }
    let mut parsed = parse_head(&head).unwrap();
    parsed.body = body.as_bytes().to_vec();
    parsed
}

fn body(response: &cascade_cli::network::http::Response) -> serde_json::Value {
    serde_json::from_slice(&response.body).unwrap()
}

fn setup() -> (extras::tmp::TempDir, String) {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    cascade_cli::features::set(ws, "gateway", true).unwrap();
    cascade_cli::api::upsert(
        ws,
        cascade_cli::api::ProviderInput {
            id: "openai".into(),
            kind: cascade_cli::api::ProviderKind::OpenAI,
            base_url: "https://api.openai.com/v1".into(),
            api_key_env: None,
            default_model: Some("gpt-5".into()),
        },
        false,
    )
    .unwrap();
    cascade_cli::api::set_key(ws, "openai", "sk-test-key").unwrap();
    let (key, secret) =
        gateway::create_key(ws, "Editor plugin", Scopes::default(), Limits { per_minute: 3, ..Limits::default() })
            .unwrap();
    assert!(secret.starts_with(&format!("tk_{}_", key.id)));
    assert!(serde_json::to_string(&gateway::keys(ws).unwrap()).unwrap().find("hash").is_none());
    (dir, secret)
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_need_the_switch_the_right_host_and_no_web_origin() {
    let (dir, secret) = setup();
    let ws = dir.path();
    let gateway = Gateway::new(ws, 8686, None);
    let auth = format!("Bearer {secret}");
    assert_eq!(gateway.handle(request("GET", "/v1/models", &[], "")).await.status, 401);
    assert_eq!(
        gateway
            .handle(request("GET", "/v1/models", &[("Authorization", "Bearer tk_000000000000_nope")], ""))
            .await
            .status,
        401
    );
    let mut rebinding = request("GET", "/v1/models", &[("Authorization", &auth)], "");
    rebinding.headers.insert("host".into(), "evil.example:8686".into());
    assert_eq!(gateway.handle(rebinding).await.status, 403);
    let from_page = gateway
        .handle(request("GET", "/v1/models", &[("Authorization", &auth), ("Origin", "https://evil.example")], ""))
        .await;
    assert_eq!(from_page.status, 403);
    cascade_cli::features::set(ws, "gateway", false).unwrap();
    assert_eq!(gateway.handle(request("GET", "/v1/models", &[("Authorization", &auth)], "")).await.status, 503);
}

#[tokio::test(flavor = "multi_thread")]
async fn each_new_app_is_approved_on_the_desktop_and_scopes_apply() {
    let (dir, secret) = setup();
    let ws = dir.path();
    let seen: Arc<Mutex<Vec<Pending>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let gateway = Gateway::new(ws, 8686, Some(Arc::new(move |p| sink.lock().unwrap().push(p))));
    let auth = format!("Bearer {secret}");
    let ask = |agent: &'static str| {
        let gateway = gateway.clone();
        let auth = auth.clone();
        tokio::spawn(async move {
            gateway.handle(request("GET", "/v1/models", &[("Authorization", &auth), ("User-Agent", agent)], "")).await
        })
    };

    let waiting = ask("editor/1.0");
    let pending = loop {
        if let Some(p) = seen.lock().unwrap().first().cloned() {
            break p;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };
    assert_eq!((pending.client_label.as_str(), pending.code.len()), ("editor/1.0", 6));
    assert_eq!(gateway.pending().len(), 1);
    gateway.answer(&pending.id, true).unwrap();
    let models = waiting.await.unwrap();
    assert_eq!(models.status, 200);
    assert!(body(&models)["data"].as_array().unwrap().is_empty(), "cloud models stay hidden without the cloud scope");
    assert_eq!(gateway::keys(ws).unwrap()[0].clients.len(), 1);

    let again = ask("editor/1.0").await.unwrap();
    assert_eq!(again.status, 200);
    assert_eq!(seen.lock().unwrap().len(), 1);

    let other = ask("other-app/2.0");
    let second = loop {
        if let Some(p) = seen.lock().unwrap().get(1).cloned() {
            break p;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };
    gateway.answer(&second.id, false).unwrap();
    assert_eq!(other.await.unwrap().status, 403);

    let key = gateway::keys(ws).unwrap()[0].clone();
    gateway::update_key(
        ws,
        &key.id,
        None,
        Scopes { cloud: true, ..Scopes::default() },
        Limits { per_minute: 3, ..Limits::default() },
    )
    .unwrap();
    let listed = ask("editor/1.0").await.unwrap();
    assert!(body(&listed)["data"].as_array().unwrap().iter().any(|m| m["id"] == "provider:openai:gpt-5"));
    assert_eq!(ask("editor/1.0").await.unwrap().status, 429);

    let chat = gateway
        .handle(request(
            "POST",
            "/v1/chat/completions",
            &[("Authorization", &auth), ("User-Agent", "editor/1.0")],
            r#"{"model":"local:missing","messages":[{"role":"user","content":"hi"}]}"#,
        ))
        .await;
    assert!(chat.status == 400 || chat.status == 429);

    gateway::revoke(ws, &key.id).unwrap();
    assert_eq!(ask("editor/1.0").await.unwrap().status, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_gateway_listens_on_loopback_and_answers_json() {
    let (dir, _) = setup();
    let port = 20000 + (std::process::id() % 20000) as u16;
    let gateway = Gateway::new(dir.path(), port, None);
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(gateway::serve(gateway, async move {
        let _ = stopped.await;
    }));
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(format!("GET /v1/models HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes()).await.unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).await.unwrap();
    assert!(
        reply.starts_with("HTTP/1.1 401") && reply.contains("application/json") && reply.contains("invalid_api_key"),
        "{reply}"
    );
    let _ = stop.send(());
    server.await.unwrap().unwrap();
}

#[test]
fn billing_uses_your_prices_and_marks_token_counts_as_estimates() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    let mut billing = gateway::Billing::default();
    billing
        .prices
        .insert("provider:openai:gpt-5".into(), gateway::Price { input_per_million: 1.0, output_per_million: 2.0 });
    billing.monthly_budget = Some(5.0);
    gateway::set_billing(ws, &billing).unwrap();
    assert_eq!(gateway::billing(ws), billing);
    billing.monthly_budget = Some(-1.0);
    assert!(gateway::set_billing(ws, &billing).is_err());
    assert_eq!(gateway::estimate_tokens("abcdefgh"), 2);
    let totals = gateway::totals(ws, None, chrono::Utc::now() - chrono::Duration::days(30)).unwrap();
    assert!(totals.estimated && totals.requests == 0);
}
