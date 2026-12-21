//! Checks of the app's attack surface: no code opens an unexpected listening socket, and the desktop web view cannot
//! reach remote origins.

use std::path::{Path, PathBuf};

fn rust_sources(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "target" || name == "gen" || name == "node_modules") {
                continue;
            }
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_code_path_opens_a_listening_socket() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the harness sits in the repository");
    let mut files = Vec::new();
    for crate_sources in ["harness/src", "frontend/src-tauri/src", "se/src", "browser/src"] {
        rust_sources(&manifest.join(crate_sources), &mut files);
    }
    assert!(!files.is_empty());
    let forbidden = [
        "TcpListener",
        "UdpSocket",
        "UnixListener",
        "0.0.0.0",
        "axum",
        "hyper::server",
        "warp::serve",
        "actix_web",
        "tiny_http",
    ];
    let reviewed = [
        // The resolver's connected client socket, checked below.
        // The shared HTTP server takes a listener its caller has bound; it binds nothing itself.
        // Tests of the client against a throwaway server on an ephemeral loopback port.
        // The standalone browser proxy refuses any address but loopback, checked below.
        ("browser/src/main.rs", "TcpListener"),
        ("harness/src/connectors/oauth.rs", "TcpListener"),
        ("se/src/server.rs", "TcpListener"),
        // The standalone SE server (the Docker image) is a listener by design; it is not part of the Cascade apps.
        ("se/src/main.rs", "TcpListener"),
        // The browser's filtering proxy, on an ephemeral loopback port.
        ("browser/src/proxy.rs", "TcpListener"),
        ("frontend/src-tauri/src/browser.rs", "TcpListener"),
        ("harness/src/gateway.rs", "TcpListener"),
        // `lan_address` connects a UDP socket to a documentation address to learn which interface routes outward;
        // nothing is sent or received on it.
        ("harness/src/gateway.rs", "UdpSocket"),
        ("harness/src/fleet.rs", "TcpListener"),
        ("harness/src/serve.rs", "TcpListener"),
        ("harness/src/gateway.rs", "0.0.0.0"),
        ("se/src/filters.rs", "0.0.0.0"),
    ];
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let relative = file.strip_prefix(manifest).unwrap().to_string_lossy().replace('\\', "/");
        for needle in forbidden {
            if reviewed.contains(&(relative.as_str(), needle)) {
                continue;
            }
            assert!(
                !text.contains(needle),
                "{} contains {needle}; Cascade exposes no network listener, so an API surface needs an explicit design with authentication and an origin allowlist first",
                file.display()
            );
        }
    }
    let dns = std::fs::read_to_string(manifest.join("../Netwrd/crates/net-dns/src/dns.rs")).unwrap();
    let dns: String = dns.split_whitespace().collect();
    assert!(
        dns.contains("socket.connect(") && !dns.contains(".accept(") && !dns.contains("recv_from"),
        "the resolver socket must stay a connected client socket"
    );
    let oauth = std::fs::read_to_string(manifest.join("harness/src/connectors/oauth.rs")).unwrap();
    assert_eq!(oauth.matches("TcpListener::bind(").count(), 1);
    assert!(
        oauth.contains("TcpListener::bind(\"127.0.0.1:0\")"),
        "the sign-in callback may only listen on an ephemeral loopback port"
    );
    assert!(
        oauth.contains("tokio::time::timeout(CALLBACK_TIMEOUT") && oauth.contains("peer.ip().is_loopback()"),
        "the sign-in callback must be short-lived and loopback-only"
    );
    let se = std::fs::read_to_string(manifest.join("se/src/server.rs")).unwrap();
    let standalone = std::fs::read_to_string(manifest.join("se/src/main.rs")).unwrap();
    assert!(
        standalone.contains("default_value = \"127.0.0.1:8080\""),
        "the self-hosted search server listens on loopback unless the operator chooses otherwise"
    );
    let gateway = std::fs::read_to_string(manifest.join("harness/src/gateway.rs")).unwrap();
    assert_eq!(gateway.matches("UdpSocket::bind(").count(), 1);
    assert!(
        !gateway.contains("recv_from")
            && !gateway.contains("send_to")
            && gateway.contains("socket.connect((\"192.0.2.1\", 9))"),
        "the gateway's UDP socket only finds the outward interface"
    );
    assert_eq!(gateway.matches("TcpListener::bind(").count(), 1);
    // Loopback unless the person turns on the local network; then only LAN peers are answered, and only over HTTPS.
    assert!(
        gateway.contains("SocketAddr::from((if lan { [0, 0, 0, 0] } else { [127, 0, 0, 1] }, gateway.port))"),
        "the API gateway listens on loopback unless the local network is turned on"
    );
    assert!(
        gateway.contains("if !(peer.ip().is_loopback() || lan && crate::network::is_lan(peer.ip()))"),
        "the API gateway answers only this computer and, with LAN on, the local network"
    );
    assert!(
        gateway.contains("(false, _) if peer.ip().is_loopback() => answer(") && gateway.contains("\"https_required\""),
        "other devices must use HTTPS"
    );
    assert!(
        gateway.contains("\"origin\"")
            && gateway.contains("unexpected host")
            && gateway.contains("constant_eq(")
            && gateway.contains("approval_required"),
        "the API gateway rejects web origins and rebinding hosts and needs a key plus app approval"
    );
    for (name, test) in [
        ("../Netwrd/crates/net-client/src/compat.rs", "#[cfg(test)]"),
        ("../Netwrd/crates/net-client/src/connect.rs", "#[cfg(test)]"),
    ] {
        let text = std::fs::read_to_string(manifest.join(name)).unwrap();
        let bind = text.find("TcpListener::bind(").unwrap();
        assert!(
            text[..bind].contains(test) && text[bind..].starts_with("TcpListener::bind(\"127.0.0.1:0\")"),
            "{name} binds only in its tests, on loopback"
        );
    }
    let proxy = std::fs::read_to_string(manifest.join("browser/src/main.rs")).unwrap();
    assert!(
        proxy.contains("ensure!(args.listen.ip().is_loopback()"),
        "the standalone browser proxy only listens on loopback"
    );
    let http = std::fs::read_to_string(manifest.join("../Netwrd/crates/net-http/src/http.rs")).unwrap();
    for (header, value) in [
        ("content-security-policy", "\"default-src 'none'"),
        ("x-content-type-options", "\"nosniff\""),
        ("referrer-policy", "\"no-referrer\""),
        ("x-frame-options", "\"DENY\""),
        ("cache-control", "\"no-store\""),
    ] {
        let want: String = format!("\"{header}\",{value}").split_whitespace().collect();
        assert!(http.split_whitespace().collect::<String>().contains(&want), "local servers must send {header}");
    }
    assert!(
        http.contains("transfer-encoding") && http.contains("max_head") && http.contains("max_body"),
        "local servers bound requests"
    );
    assert!(
        se.contains("netwrd::http") && se.contains("MAX_HEAD_BYTES") && se.contains("MAX_BODY_BYTES"),
        "the search server uses the shared bounded parser"
    );
    assert!(
        !se.contains("println!") && !se.contains("eprintln!") && !se.contains("log::"),
        "the search server keeps no request logs"
    );
}

#[test]
fn the_desktop_webview_cannot_reach_remote_origins() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let config: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(manifest.join("../frontend/src-tauri/tauri.conf.json")).unwrap())
            .unwrap();
    let csp = config["app"]["security"]["csp"].as_str().expect("the desktop app declares a content security policy");
    let directives: Vec<&str> = csp.split(';').map(str::trim).filter(|x| !x.is_empty()).collect();
    let directive = |name: &str| directives.iter().find(|d| d.split_whitespace().next() == Some(name)).copied();
    assert_eq!(directive("default-src"), Some("default-src 'self'"));
    for directive in &directives {
        let mut parts = directive.split_whitespace();
        let name = parts.next().unwrap();
        for part in parts {
            let inline_style =
                part == "'unsafe-inline'" && matches!(name, "style-src" | "style-src-attr" | "style-src-elem");
            let embedded = part == "data:" && matches!(name, "img-src" | "font-src");
            // The app's own URI schemes, served by Rust inside the app (`register_asynchronous_uri_scheme_protocol`):
            // chat media for pictures and video, sandboxed viewers in frames. Each appears in both of the forms
            // webviews use (`media:` on macOS and Linux, `http://media.localhost` on Windows).
            let own = |scheme: &str| part == format!("{scheme}:") || part == format!("http://{scheme}.localhost");
            let local = (own("media") && matches!(name, "img-src" | "media-src"))
                || (part == "blob:" && name == "media-src")
                || ((own("artifact") || own("document")) && name == "frame-src");
            assert!(
                part == "'self'"
                    || part == "ipc:"
                    || part == "http://ipc.localhost"
                    || inline_style
                    || embedded
                    || local,
                "CSP source {part} in {name} lets the webview reach something other than the app and its IPC bridge"
            );
        }
    }
    let lib = std::fs::read_to_string(manifest.join("../frontend/src-tauri/src/lib.rs")).unwrap();
    for registered in ["gallery::SCHEME", "viewers::ARTIFACT", "viewers::DOCUMENT"] {
        assert!(
            lib.contains(&format!("register_asynchronous_uri_scheme_protocol({registered}")),
            "{registered} is served by the app itself"
        );
    }
    assert_eq!(directive("script-src"), Some("script-src 'self'"));
    assert!(!csp.contains("unsafe-eval") && !csp.contains('*'));
    let capability: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(manifest.join("../frontend/src-tauri/capabilities/default.json")).unwrap(),
    )
    .unwrap();
    // Window controls for the frameless window and the native open dialog: none of them reaches the network.
    let allowed = [
        "core:default",
        "dialog:allow-open",
        "core:window:allow-minimize",
        "core:window:allow-toggle-maximize",
        "core:window:allow-internal-toggle-maximize",
        "core:window:allow-close",
        "core:window:allow-start-dragging",
        "core:window:allow-is-maximized",
    ];
    for permission in capability["permissions"].as_array().expect("the capability lists permissions") {
        let permission = permission.as_str().expect("permissions are names");
        assert!(
            allowed.contains(&permission),
            "the desktop capability grants {permission}, which has not been reviewed"
        );
    }
    assert!(capability.get("remote").is_none(), "remote origins must not receive IPC capabilities");
}
