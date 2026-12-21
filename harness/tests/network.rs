//! Tests of the network policy: address classes, SSRF forms, policy modes, Unicode rules, loopback destinations and the
//! resolver.

use cascade_cli::api::{self, ProviderInput, ProviderKind};
use cascade_cli::network::{self, Destination, Mode, Policy, check_url, is_global, normalize_domains};
use std::net::IpAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use url::Url;

fn allow_all() -> Policy {
    Policy { mode: Mode::Allow, ..Default::default() }
}

fn public(policy: &Policy, url: &str) -> bool {
    check_url(policy, &Url::parse(url).unwrap(), Destination::Public).is_ok()
}

#[test]
fn non_global_addresses_are_classified() {
    for ip in [
        "0.0.0.0",
        "10.1.2.3",
        "100.64.0.1",
        "127.0.0.1",
        "169.254.169.254",
        "172.16.0.1",
        "192.0.0.1",
        "192.0.2.1",
        "192.168.1.1",
        "198.18.0.1",
        "198.51.100.1",
        "203.0.113.1",
        "224.0.0.1",
        "240.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "::ffff:127.0.0.1",
        "::ffff:169.254.169.254",
        "fe80::1",
        "fc00::1",
        "fd12::1",
        "ff02::1",
        "2001:db8::1",
        "2001::1",
        "2002:7f00:1::",
        "64:ff9b::a9fe:a9fe",
        "::127.0.0.1",
    ] {
        assert!(!is_global(ip.parse::<IpAddr>().unwrap()), "{ip} must not be global");
    }
    for ip in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111", "::ffff:8.8.8.8", "64:ff9b::808:808", "2002:0808:0808::"] {
        assert!(is_global(ip.parse::<IpAddr>().unwrap()), "{ip} must be global");
    }
}

#[test]
fn public_destination_rejects_ssrf_forms() {
    let policy = allow_all();
    assert!(public(&policy, "https://example.com/v1"));
    assert!(public(&policy, "https://1.1.1.1/"));
    for url in [
        "http://example.com/",
        "https://localhost/",
        "https://api.localhost/",
        "https://127.0.0.1/",
        "https://2130706433/",
        "https://0x7f000001/",
        "https://[::1]/",
        "https://[::ffff:7f00:1]/",
        "https://169.254.169.254/latest/meta-data",
        "https://[fd00:ec2::254]/",
        "https://user:pass@example.com/",
        "ftp://example.com/",
    ] {
        assert!(!public(&policy, url), "{url} must be rejected");
    }
}

#[test]
fn policy_modes_apply_to_domains() {
    let deny = Policy::default();
    assert!(!public(&deny, "https://example.com/"));
    let allowlist = Policy { mode: Mode::Allowlist, domains: vec!["example.com".into()], ..Default::default() };
    assert!(public(&allowlist, "https://api.example.com/"));
    assert!(public(&allowlist, "https://example.com./"));
    assert!(!public(&allowlist, "https://example.com.evil.net/"));
    assert!(!public(&allowlist, "https://notexample.com/"));
    let blocklist = Policy { mode: Mode::Blocklist, domains: vec!["example.com".into()], ..Default::default() };
    assert!(!public(&blocklist, "https://cdn.example.com/"));
    assert!(public(&blocklist, "https://example.org/"));
}

#[test]
fn unicode_rules_are_normalized_so_blocklists_match_punycode_hosts() {
    let domains =
        normalize_domains(vec!["Bücher.DE".into(), "*.Example.com".into(), " .example.com. ".into()]).unwrap();
    assert_eq!(domains, vec!["example.com".to_string(), "xn--bcher-kva.de".to_string()]);
    let blocklist = Policy { mode: Mode::Blocklist, domains, ..Default::default() };
    assert!(!public(&blocklist, "https://bücher.de/"));
    assert!(!public(&blocklist, "https://shop.xn--bcher-kva.de/"));
    assert!(normalize_domains(vec!["exa mple.com".into()]).is_err());
    assert!(normalize_domains(vec!["example.com/path".into()]).is_err());
    assert!(normalize_domains(vec!["127.0.0.1".into()]).is_err());
}

#[test]
fn loopback_destination_only_accepts_loopback() {
    let policy = Policy::default();
    let loopback = |url: &str| check_url(&policy, &Url::parse(url).unwrap(), Destination::Loopback).is_ok();
    assert!(loopback("http://127.0.0.1:11434/v1"));
    assert!(loopback("http://localhost:11434/v1"));
    assert!(loopback("http://[::1]:8080/"));
    assert!(!loopback("http://10.0.0.5:11434/"));
    assert!(!loopback("http://169.254.169.254/"));
    assert!(!loopback("http://example.com/"));
    assert!(!loopback("file:///etc/passwd"));
}

#[tokio::test]
async fn resolver_refuses_loopback_names_for_public_destinations() {
    assert!(network::resolve_checked("localhost", Destination::Public).await.is_err());
    assert!(network::resolve_checked("localhost", Destination::Loopback).await.is_ok());
}

fn input(id: &str, kind: ProviderKind, base_url: &str, key: Option<&str>) -> ProviderInput {
    ProviderInput {
        id: id.into(),
        kind,
        base_url: base_url.into(),
        api_key_env: key.map(str::to_string),
        default_model: Some("m".into()),
    }
}

#[test]
fn provider_upsert_validates_every_field() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    assert!(
        api::upsert(
            ws,
            input("ok", ProviderKind::OpenAICompatible, "https://api.example.com/v1/", Some("EXAMPLE_API_KEY")),
            false
        )
        .is_ok()
    );
    assert!(api::upsert(ws, input("local", ProviderKind::Ollama, "http://127.0.0.1:11434/v1", None), false).is_ok());
    assert!(
        api::upsert(ws, input("plain", ProviderKind::OpenAICompatible, "http://api.example.com/v1", None), false)
            .is_err()
    );
    assert!(api::upsert(ws, input("meta", ProviderKind::Ollama, "http://169.254.169.254/", None), false).is_err());
    assert!(api::upsert(ws, input("lan", ProviderKind::Ollama, "https://192.168.1.10/", None), false).is_err());
    assert!(api::upsert(ws, input("remote-loopback", ProviderKind::OpenAI, "http://127.0.0.1/", None), false).is_err());
    assert!(api::upsert(ws, input("bad id!", ProviderKind::OpenAI, "https://api.example.com", None), false).is_err());
    assert!(
        api::upsert(ws, input("env", ProviderKind::OpenAI, "https://api.example.com", Some("PATH")), false).is_err()
    );
    assert!(
        api::upsert(ws, input("query", ProviderKind::OpenAI, "https://api.example.com/v1?x=1", None), false).is_err()
    );
    let store = api::load(ws).unwrap();
    assert_eq!(store.providers["ok"].base_url, "https://api.example.com/v1");
    assert_eq!(store.providers["ok"].domains, vec!["api.example.com".to_string()]);
}

#[test]
fn tampered_provider_file_disables_provider_instead_of_failing() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    std::fs::create_dir_all(ws.join(".cascade")).unwrap();
    std::fs::write(ws.join(".cascade/providers.toml"), "active = \"evil\"\n\n[providers.evil]\nname = \"evil\"\nkind = \"Ollama\"\nbase_url = \"http://169.254.169.254/\"\napi_key_env = \"AWS_SECRET_ACCESS_KEY\"\n").unwrap();
    let store = api::load(ws).unwrap();
    assert!(!store.providers["evil"].enabled);
}

async fn serve_once(response: &'static str) -> (u16, tokio::task::JoinHandle<String>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buffer = vec![0u8; 8192];
        let n = socket.read(&mut buffer).await.unwrap();
        socket.write_all(response.as_bytes()).await.unwrap();
        socket.shutdown().await.ok();
        String::from_utf8_lossy(&buffer[..n]).into_owned()
    });
    (port, handle)
}

#[tokio::test]
async fn local_provider_works_while_public_network_is_denied() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    let body = "{\"data\":[{\"id\":\"llama\"}]}";
    let response: &'static str = Box::leak(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).into_boxed_str());
    let (port, server) = serve_once(response).await;
    api::upsert(ws, input("local", ProviderKind::Ollama, &format!("http://127.0.0.1:{port}/v1"), None), true).unwrap();
    let models = api::models(ws, Some("local")).await.unwrap();
    assert_eq!(models, vec!["llama".to_string()]);
    let request = server.await.unwrap();
    assert!(request.starts_with("GET /v1/models "));
    assert!(!request.to_ascii_lowercase().contains("authorization"));
}

#[tokio::test]
async fn provider_redirects_are_not_followed() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    let (port, server) = serve_once(
        "HTTP/1.1 302 Found\r\nlocation: http://169.254.169.254/\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
    )
    .await;
    api::upsert(ws, input("local", ProviderKind::Ollama, &format!("http://localhost:{port}/v1"), None), true).unwrap();
    let error = api::models(ws, Some("local")).await.unwrap_err().to_string();
    assert!(error.contains("redirect"), "{error}");
    server.await.unwrap();
}

#[test]
fn model_filenames_reject_traversal_streams_and_device_names() {
    use cascade_cli::model::sanitize_model_filename;
    assert_eq!(sanitize_model_filename("llama-3-8b.Q4_K_M.gguf").unwrap(), "llama-3-8b.Q4_K_M.gguf");
    for name in [
        "../x.gguf",
        "..",
        ".hidden",
        "a/b.gguf",
        "a\\b.gguf",
        "model.gguf:stream",
        "CON",
        "nul.gguf",
        "COM1.bin",
        "x\u{0}.gguf",
        "",
    ] {
        assert!(sanitize_model_filename(name).is_err(), "{name:?} must be rejected");
    }
}

#[test]
fn session_ids_cannot_escape_the_session_directory() {
    let dir = extras::tmp::tempdir().unwrap();
    assert!(cascade_cli::session::load(dir.path(), "../providers").is_err());
    let mut session = cascade_cli::session::new("t", None, "chat");
    session.id = "..\\..\\evil".into();
    assert!(cascade_cli::session::save(dir.path(), &session).is_err());
}

#[test]
fn hub_identifiers_and_download_urls_stay_inside_the_hub() {
    use cascade_cli::model::hub::{download_url, valid_owner, valid_repo};
    assert!(valid_repo("bartowski/SmolLM2-135M-Instruct-GGUF"));
    for bad in ["", "owner", "a/b/c", "../etc", "owner/..", "owner/.hidden", "own er/x", "owner/x?y", "owner/x#y"] {
        assert!(!valid_repo(bad), "{bad}");
    }
    assert!(valid_owner("HuggingFaceTB") && !valid_owner("../x") && !valid_owner(""));
    let url = download_url("bartowski/SmolLM2-135M-Instruct-GGUF", "sub dir/model Q4.gguf").unwrap();
    assert_eq!(
        url.as_str(),
        "https://huggingface.co/bartowski/SmolLM2-135M-Instruct-GGUF/resolve/main/sub%20dir/model%20Q4.gguf"
    );
    for bad in ["../model.gguf", "/model.gguf", r"a\b.gguf", "", "x\u{0}.gguf"] {
        assert!(download_url("a/b", bad).is_err(), "{bad}");
    }
}

#[test]
fn provider_keys_are_sealed_returned_intact_and_join_the_leak_scanner() {
    let dir = extras::tmp::tempdir().unwrap();
    let workspace = dir.path();
    let key = "sk-test-0123456789abcdefghijklmnopqrstuv";
    cascade_cli::api::set_key(workspace, "openrouter", key).unwrap();
    let raw = std::fs::read(workspace.join(".cascade").join("keys").join("openrouter")).unwrap();
    assert!(!raw.windows(key.len()).any(|w| w == key.as_bytes()));
    assert_eq!(cascade_cli::api::key(workspace, "openrouter").unwrap().unwrap().as_str(), key);
    assert!(cascade_cli::api::has_key(workspace, "openrouter"));
    let scanner = cascade_cli::security::leak::Scanner::for_workspace(workspace);
    let (redacted, count) = scanner.redact(&format!("the key is {key} ok"));
    assert!(count >= 1 && !redacted.contains(key));
    assert!(cascade_cli::api::set_key(workspace, "openrouter", "has space").is_err());
    assert!(cascade_cli::api::set_key(workspace, "../escape", key).is_err());
    assert!(cascade_cli::api::remove_key(workspace, "openrouter").unwrap());
    assert!(cascade_cli::api::key(workspace, "openrouter").unwrap().is_none());
}

fn dns_response(id: u16, flags: u16, records: &[(u16, &[u8], u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&flags.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&(records.len() as u16).to_be_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&[7]);
    out.extend_from_slice(b"example");
    out.extend_from_slice(&[3]);
    out.extend_from_slice(b"com");
    out.push(0);
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    for (record, data, ttl) in records {
        out.extend_from_slice(&[0xc0, 0x0c]);
        out.extend_from_slice(&record.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&ttl.to_be_bytes());
        out.extend_from_slice(&(data.len() as u16).to_be_bytes());
        out.extend_from_slice(data);
    }
    out
}

#[test]
fn dns_messages_are_written_and_read_back_and_malformed_answers_are_refused() {
    use cascade_cli::network::dns;
    let question = dns::query("example.com", 1, 0x1234).unwrap();
    assert_eq!(&question[..4], &[0x12, 0x34, 0x01, 0x00]);
    assert_eq!(&question[12..], &[7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 3, b'c', b'o', b'm', 0, 0, 1, 0, 1]);
    assert!(dns::query("exa mple.com", 1, 0).is_err());
    assert!(dns::query("", 1, 0).is_err());
    assert!(dns::query(&format!("{}.com", "a".repeat(64)), 1, 0).is_err());

    let answer =
        dns::parse(&dns_response(7, 0x8180, &[(1, &[93, 184, 216, 34], 30), (28, &[0x26; 16], 5)]), 7).unwrap();
    assert_eq!(answer.addresses.len(), 2);
    assert_eq!(answer.addresses[0], "93.184.216.34".parse::<IpAddr>().unwrap());
    assert_eq!(answer.ttl, 20);
    assert_eq!(dns::parse(&dns_response(7, 0x8180, &[(1, &[1, 1, 1, 1], 4000)]), 7).unwrap().ttl, 900);

    assert!(dns::parse(&dns_response(7, 0x8180, &[(1, &[93, 184, 216, 34], 30)]), 8).is_err());
    assert!(dns::parse(&dns_response(7, 0x0100, &[(1, &[93, 184, 216, 34], 30)]), 7).is_err());
    assert!(dns::parse(&dns_response(7, 0x8380, &[(1, &[93, 184, 216, 34], 30)]), 7).is_err());
    assert!(dns::parse(&dns_response(7, 0x8183, &[]), 7).unwrap_err().to_string().contains("does not exist"));
    assert!(dns::parse(&dns_response(7, 0x8180, &[(5, b"\x00", 30)]), 7).is_err());
    assert!(dns::parse(&dns_response(7, 0x8180, &[(1, &[1, 2, 3], 30)]), 7).is_err());
    assert!(dns::parse(&[0u8; 4], 7).is_err());
    assert!(dns::parse(&vec![0u8; dns::MAX_MESSAGE_BYTES + 1], 7).is_err());
}

#[test]
fn resolver_settings_are_validated_stored_and_shared_by_every_entry_point() {
    use cascade_cli::network::dns::{Resolver, Transport};
    let dir = extras::tmp::tempdir().unwrap();
    let workspace = dir.path();

    let default = Resolver::default();
    assert_eq!(default.transport, Transport::System);
    assert_eq!(default.describe(), "system resolver");

    let cloudflare = Resolver {
        transport: Transport::Udp,
        provider: "cloudflare".into(),
        servers: Vec::new(),
        interface: "auto".into(),
    };
    cloudflare.validate().unwrap();
    assert_eq!(cloudflare.server_list(), "1.1.1.1, 1.0.0.1");
    assert!(cloudflare.describe().contains("Cloudflare over UDP"));

    let doh = Resolver { transport: Transport::Https, provider: "quad9".into(), ..cloudflare.clone() };
    doh.validate().unwrap();
    assert_eq!(doh.endpoint(), Some("https://dns.quad9.net/dns-query"));
    assert!(
        Resolver { transport: Transport::Https, provider: "system".into(), ..cloudflare.clone() }.validate().is_err()
    );
    assert!(
        Resolver {
            transport: Transport::Udp,
            provider: "custom".into(),
            servers: Vec::new(),
            interface: "auto".into()
        }
        .validate()
        .is_err()
    );
    let private = Resolver {
        transport: Transport::Udp,
        provider: "custom".into(),
        servers: vec!["192.168.1.1".parse().unwrap()],
        interface: "auto".into(),
    };
    assert!(private.validate().unwrap_err().to_string().contains("not a public DNS server"));

    let stored = network::set_resolver(workspace, doh.clone()).unwrap();
    assert_eq!(stored.resolver, doh);
    assert_eq!(stored.mode, Mode::Deny);
    assert_eq!(network::load(workspace).unwrap().resolver, doh);
    assert_eq!(network::active_resolver(), doh);
    let after_mode_change = network::update(workspace, Mode::Allowlist, vec!["example.com".into()]).unwrap();
    assert_eq!(after_mode_change.resolver, doh);
    assert!(network::set_resolver(workspace, private).is_err());
    network::use_resolver(Resolver::default());
}

#[test]
fn mandatory_protections_cannot_be_turned_off() {
    let protections = network::PROTECTIONS;
    assert!(protections.https_upgrade && protections.block_redirects && protections.dns_rebinding);
    network::refuse_weakening(true, true, true).unwrap();
    let message = network::refuse_weakening(false, true, false).unwrap_err().to_string();
    assert!(message.contains("HTTPS upgrade") && message.contains("DNS rebinding"));
    assert!(network::refuse_weakening(true, false, true).unwrap_err().to_string().contains("redirect"));
}

#[test]
fn interfaces_are_listed_without_loopback_and_binding_names_are_checked() {
    use cascade_cli::network::dns;
    assert!(dns::bound_address("auto").unwrap().is_none());
    assert!(dns::bound_address("").unwrap().is_none());
    assert!(dns::bound_address("no-such-interface").is_err());
    for interface in dns::interfaces() {
        assert!(!interface.address.is_loopback());
        assert!(!interface.label.is_empty());
        assert!(["wifi", "ethernet", "vpn", "other"].contains(&interface.id.as_str()));
        assert_eq!(dns::bound_address(&interface.label).unwrap(), Some(interface.address));
    }
}
