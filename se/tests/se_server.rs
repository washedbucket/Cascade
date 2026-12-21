//! Tests of SE's server: request parsing, per-visitor containers, cookies, the access token and error pages.

use se::server::{self, Config, Request, Server};
use std::collections::HashMap;
use std::net::IpAddr;

fn request(method: &str, target: &str, cookies: &[(&str, &str)], body: &str) -> Request {
    let mut parsed = server::parse_head(&format!("{method} {target} HTTP/1.1\r\nHost: x")).unwrap();
    parsed.cookies = cookies.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<HashMap<_, _>>();
    parsed.body = body.as_bytes().to_vec();
    parsed
}

fn cookie<'a>(response: &'a server::Response, name: &str) -> Option<&'a str> {
    response
        .cookies
        .iter()
        .find(|c| c.starts_with(&format!("{name}=")))
        .map(|c| c[name.len() + 1..].split(';').next().unwrap())
}

const PEER: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(203, 0, 113, 7));

fn server(rate: usize, token: Option<&str>) -> (extras::tmp::TempDir, std::sync::Arc<Server>) {
    let dir = extras::tmp::tempdir().unwrap();
    let config = Config {
        data: dir.path().to_path_buf(),
        requests_per_minute: rate,
        access_token: token.map(str::to_string),
        ..Config::default()
    };
    let server = Server::new(config).unwrap();
    (dir, server)
}

#[test]
fn request_heads_are_parsed_strictly() {
    assert!(server::parse_head("GET /search?q=rust&c=news HTTP/1.1\r\nCookie: sid=abc; prefs=1.x").is_ok());
    let parsed = server::parse_head("GET /search?q=rust%20lang HTTP/1.1\r\nCookie: sid=abc; prefs=1.x").unwrap();
    assert_eq!(parsed.query["q"], "rust lang");
    assert_eq!(parsed.cookies["sid"], "abc");
    for bad in [
        "DELETE / HTTP/1.1",
        "GET /../etc/passwd HTTP/1.1",
        "GET / HTTP/2",
        "GET  / HTTP/1.1",
        "GET relative HTTP/1.1",
        "POST / HTTP/1.1\r\nTransfer-Encoding: chunked",
        "POST / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2",
        "GET / HTTP/1.1\r\nBad Header: x",
    ] {
        assert!(server::parse_head(bad).is_err(), "{bad}");
    }
    assert_eq!(server::escape("<script>\"x'&"), "&lt;script&gt;&quot;x&#39;&amp;");
}

#[tokio::test]
async fn every_visitor_gets_an_isolated_container_that_closes_on_abuse() {
    let (_dir, server) = server(3, None);
    let first = server.handle(request("GET", "/", &[], ""), PEER).await;
    assert_eq!(first.status, 200);
    let sid = cookie(&first, "sid").unwrap().to_string();
    assert_eq!(sid.len(), 32);
    assert!(first.cookies[0].contains("HttpOnly") && first.cookies[0].contains("SameSite=Strict"));
    let second = server.handle(request("GET", "/", &[("sid", &sid)], ""), PEER).await;
    assert!(cookie(&second, "sid").is_none());
    let other = server.handle(request("GET", "/", &[("sid", "ffffffffffffffffffffffffffffffff")], ""), PEER).await;
    assert_ne!(cookie(&other, "sid").unwrap(), sid);
    assert_eq!(server.containers(), 2);

    let mut statuses = Vec::new();
    for _ in 0..6 {
        statuses.push(server.handle(request("GET", "/", &[("sid", &sid)], ""), PEER).await.status);
    }
    assert!(statuses.contains(&429));
    assert_eq!(server.containers(), 1);
    let encoded = String::from_utf8(first.encode(false)).unwrap();
    for header in [
        "content-security-policy: default-src 'none'",
        "referrer-policy: no-referrer",
        "cache-control: no-store",
        "x-frame-options: DENY",
    ] {
        assert!(encoded.contains(header), "{header}");
    }
    assert!(!String::from_utf8(first.encode(true)).unwrap().contains("<form"));
}

#[tokio::test]
async fn settings_and_history_live_in_small_cookies_the_server_can_verify() {
    let (_dir, server) = server(100, None);
    let saved = server.handle(request("POST", "/settings", &[], "history=on&block_ads=on&block_dangerous=on&safe_search=strict&skip_top=1000000&blocked_sites=pinterest.com%0Awww.quora.com"), PEER).await;
    assert_eq!(saved.status, 303);
    let prefs = cookie(&saved, "prefs").unwrap().to_string();
    assert!(prefs.len() < 400);
    let settings = se::decode_settings(&prefs).unwrap();
    assert_eq!(settings.blocked_sites, vec!["pinterest.com".to_string(), "quora.com".to_string()]);
    assert_eq!(settings.skip_top, 1_000_000);
    assert!(!settings.block_trackers && settings.block_ads);
    // The settings page offers the common cut-offs up to the whole top million and marks the saved one.
    let page = server.handle(request("GET", "/settings", &[("prefs", prefs.as_str())], ""), PEER).await;
    let html = String::from_utf8(page.body).unwrap();
    assert!(html.contains("<option value=100000>Top 100,000</option>"));
    assert!(html.contains("<option value=1000000 selected>Top 1,000,000</option>"));
    let bad = server.handle(request("POST", "/settings", &[], "blocked_sites=not%20a%20site"), PEER).await;
    assert_eq!(bad.status, 400);

    let history = vec!["rust async".to_string(), "pizza".to_string()];
    let sealed = server.encode_history(&history).unwrap();
    assert!(!sealed.contains("pizza"));
    assert_eq!(server.decode_history(&sealed), history);
    let mut tampered = sealed.clone().into_bytes();
    let middle = tampered.len() / 2;
    tampered[middle] = if tampered[middle] == b'A' { b'B' } else { b'A' };
    assert!(server.decode_history(&String::from_utf8(tampered).unwrap()).is_empty());
    let (_other_dir, other) = self::server(100, None);
    assert!(other.decode_history(&sealed).is_empty());

    let cleared = server.handle(request("POST", "/history/clear", &[], ""), PEER).await;
    assert!(cleared.cookies.iter().any(|c| c.starts_with("hist=;") && c.contains("Max-Age=0")));
}

#[tokio::test]
async fn private_instances_need_the_token_and_images_need_a_signature() {
    let (_dir, server) = server(100, Some("correct-horse-battery"));
    assert_eq!(server.handle(request("GET", "/", &[], ""), PEER).await.status, 403);
    let admitted = server.handle(request("GET", "/?key=correct-horse-battery", &[], ""), PEER).await;
    assert_eq!(admitted.status, 200);
    let access = cookie(&admitted, "access").unwrap().to_string();
    assert!(!access.contains("correct-horse"));
    assert_eq!(server.handle(request("GET", "/", &[("access", &access)], ""), PEER).await.status, 200);
    assert_eq!(server.handle(request("GET", "/", &[("access", "forged")], ""), PEER).await.status, 403);

    let image = "https://upload.wikimedia.org/a.png";
    let unsigned =
        server.handle(request("GET", &format!("/img?u={image}&s=00"), &[("access", &access)], ""), PEER).await;
    assert_eq!(unsigned.status, 403);
    assert_eq!(server.sign_image(image).len(), 32);
    assert_eq!(server.handle(request("GET", "/nope", &[("access", &access)], ""), PEER).await.status, 404);
    assert_eq!(server.handle(request("POST", "/search", &[("access", &access)], ""), PEER).await.status, 405);
}

#[tokio::test]
async fn searches_return_errors_without_leaking_markup() {
    let (dir, server) = server(100, None);
    netwrd::save(dir.path(), &netwrd::Policy::default()).unwrap();
    let response = server.handle(request("GET", "/search?q=%3Cscript%3Ealert(1)%3C%2Fscript%3E", &[], ""), PEER).await;
    assert_eq!(response.status, 502);
    let html = String::from_utf8(response.body).unwrap();
    assert!(!html.contains("<script>") && html.contains("&lt;script&gt;"));
    let api = server.handle(request("GET", "/api/search?q=rust", &[], ""), PEER).await;
    assert_eq!(api.status, 502);
    assert!(String::from_utf8(api.body).unwrap().contains("policy"));
    assert_eq!(server.handle(request("GET", "/api/search?q=", &[], ""), PEER).await.status, 400);
    let engines = server::engine_policy();
    assert!(engines.domains.iter().any(|d| d == "news.google.com"));
    let hmac = server::hmac(&[7u8; 32], b"message");
    assert_eq!(hmac, server::hmac(&[7u8; 32], b"message"));
    assert_ne!(hmac, server::hmac(&[8u8; 32], b"message"));
}
