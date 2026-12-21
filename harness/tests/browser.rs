//! Tests of the browser's checks: navigation upgrades and blocks, the assistant browses only within policy, and
//! downloads are sniffed, named safely and confirmed when they can run code.

use cascade_cli::browser::{self, Decision, Download, Initiator, Options, Risk};
use cascade_cli::features;
use cascade_cli::se::filters::Resource;
use cascade_cli::se::lists;

fn blocked(decision: &Decision) -> bool {
    matches!(decision, Decision::Block { .. })
}

#[test]
fn navigation_upgrades_blocks_private_hosts_and_filters_requests() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    lists::store(ws, "easylist", "||ads.example^\nnews.example##.banner\n##.sponsored\n").unwrap();
    lists::set_enabled(ws, "easylist", true).unwrap();
    lists::store(ws, "phishing", "||evil-bank.example^\n").unwrap();
    let on = Options { local_pages: false, blocker: true };
    let doc =
        |url: &str, options: Options| browser::decide(ws, url, None, Resource::Document, Initiator::User, options);

    assert_eq!(doc("https://news.example/a", on), Decision::Allow);
    assert_eq!(doc("http://news.example/a?b=1", on), Decision::Upgrade { url: "https://news.example/a?b=1".into() });
    for url in [
        "http://192.168.1.1/",
        "http://169.254.169.254/latest/meta-data",
        "http://[fd00::1]/",
        "http://printer.local/",
        "http://router/",
        "http://10.0.0.8:8080/",
        "https://user:pw@news.example/",
        "file:///C:/Windows/win.ini",
        "javascript:alert(1)",
        "data:text/html,<b>x</b>",
    ] {
        assert!(blocked(&doc(url, on)), "{url}");
    }
    assert!(blocked(&doc("http://localhost:3000/", on)));
    assert_eq!(doc("http://localhost:3000/", Options { local_pages: true, blocker: true }), Decision::Allow);

    assert!(blocked(&browser::decide(
        ws,
        "https://ads.example/pixel.gif",
        Some("https://news.example/"),
        Resource::Image,
        Initiator::User,
        on
    )));
    assert!(!blocked(&browser::decide(
        ws,
        "https://ads.example/pixel.gif",
        Some("https://news.example/"),
        Resource::Image,
        Initiator::User,
        Options { blocker: false, ..on }
    )));
    assert!(blocked(&doc("https://login.evil-bank.example/", on)));
    assert_eq!(
        browser::decide(
            ws,
            "data:image/png;base64,AAAA",
            Some("https://news.example/"),
            Resource::Image,
            Initiator::User,
            on
        ),
        Decision::Allow
    );

    cascade_cli::se::block_site(ws, "spam.example").unwrap();
    assert!(blocked(&doc("https://www.spam.example/", on)));

    let css = browser::cosmetic_css(ws, "https://news.example/story");
    assert!(css.contains(".banner{display:none!important}") && css.contains(".sponsored"));
    assert!(!browser::cosmetic_css(ws, "https://other.example/").contains(".banner{display:none!important}"));
}

#[test]
fn the_assistant_browses_only_within_policy_and_when_ai_is_on() {
    // SE and the browser read Cascade's feature switches only once the harness is installed as their host.
    cascade_cli::hosts::install();
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    let options = Options::default();
    let assistant = |url: &str| browser::decide(ws, url, None, Resource::Document, Initiator::Assistant, options);
    assert!(blocked(&assistant("https://docs.rs/")));
    cascade_cli::network::update(ws, cascade_cli::network::Mode::Allowlist, vec!["docs.rs".into()]).unwrap();
    assert_eq!(assistant("https://docs.rs/"), Decision::Allow);
    assert!(blocked(&assistant("https://example.com/")));
    assert_eq!(
        browser::decide(ws, "https://example.com/", None, Resource::Document, Initiator::User, options),
        Decision::Allow
    );
    features::set(ws, "browser.ai", false).unwrap();
    assert!(blocked(&assistant("https://docs.rs/")));
    assert!(!browser::ai_allowed(ws));
}

#[test]
fn downloads_are_sniffed_named_safely_and_confirmed_when_they_can_run_code() {
    let dir = extras::tmp::tempdir().unwrap();
    let folder = dir.path();
    assert_eq!(browser::safe_file_name("../../evil/CON.txt"), "download-CON.txt");
    assert_eq!(browser::safe_file_name("a\u{202e}gpj.exe"), "agpj.exe");
    assert_eq!(browser::safe_file_name("report.pdf. "), "report.pdf");
    assert_eq!(browser::safe_file_name("C:\\x\\notes?.txt"), "notes.txt");

    let pdf = browser::plan_download(folder, "paper.pdf", b"%PDF-1.7\n", Some("application/pdf"));
    assert_eq!((pdf.risk, pdf.needs_confirmation), (Risk::Safe, false));
    let disguised = browser::plan_download(folder, "invoice.pdf", b"MZ\x90\x00", Some("application/pdf"));
    assert_eq!(disguised.risk, Risk::Dangerous);
    assert!(disguised.name.ends_with(".pdf.exe"));
    assert!(
        browser::plan_download(folder, "invoice.pdf.exe", b"MZ", None)
            .warnings
            .iter()
            .any(|w| w.contains("second extension"))
    );
    assert_eq!(browser::plan_download(folder, "photo.png", b"\xff\xd8\xff\xe0", None).risk, Risk::Caution);
    assert_eq!(
        browser::plan_download(folder, "setup.bin", b"\x00\x01", Some("application/x-msdownload")).risk,
        Risk::Dangerous
    );

    assert!(Download::start(&disguised, false, 1024).is_err());
    let mut download = Download::start(&pdf, false, 16).unwrap();
    download.write(b"%PDF-1.7\n").unwrap();
    let saved = download.finish(Some("https://papers.example/x.pdf")).unwrap();
    assert_eq!(saved.bytes, 9);
    assert_eq!(saved.sha256.len(), 64);
    assert_eq!(std::fs::read(&saved.path).unwrap(), b"%PDF-1.7\n");
    assert!(!folder.join("paper.pdf.part").exists());
    let again = browser::plan_download(folder, "paper.pdf", b"%PDF-", None);
    assert_eq!(again.name, "paper (1).pdf");

    let mut big = Download::start(&again, false, 4).unwrap();
    assert!(big.write(b"12345").is_err());
    drop(big);
    assert!(!folder.join("paper (1).pdf.part").exists());
}
