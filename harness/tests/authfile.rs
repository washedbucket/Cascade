//! Tests of permission files: rules are parsed under their headings, and a workspace file tightens at once but widens
//! only after approval.

use cascade_cli::config::PermissionMode;
use cascade_cli::security::authfile::{self, Effect, Subject};
use cascade_cli::security::guard::{self, Action, ActionKind, Decision, Session};

fn home() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let dir = std::env::temp_dir().join(format!("cascade-auth-home-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        unsafe { std::env::set_var("CASCADE_HOME", dir) };
    });
}

const AUTH: &str = "# Workspace authorization\n\nNotes are ignored.\n\n## Deny\n- path: secrets/**\n- command: git push\n- connector: gmail.send\n\n## Ask\n- path: src/**\n\n## Allow\n- path: docs/**\n- domain: docs.rs\n- command: cargo test\n- path: *\n\n```\n- path: ignored/**\n```\n- orphan: x\n";

#[test]
fn rules_are_parsed_under_their_headings() {
    let (rules, problems) = authfile::parse(AUTH);
    assert_eq!(rules.len(), 7);
    assert_eq!(
        (rules[0].effect, rules[0].subject, rules[0].pattern.as_str()),
        (Effect::Deny, Subject::Path, "secrets/**")
    );
    assert!(rules.iter().all(|r| r.pattern != "ignored/**" && r.pattern != "*"));
    assert!(problems.iter().any(|p| p.contains("allowing everything")));
    assert!(problems.iter().any(|p| p.contains("unknown rule kind orphan")));
    assert!(authfile::parse("- path: x").1[0].contains("heading"));
}

#[test]
fn a_workspace_file_can_tighten_at_once_but_widens_only_after_approval() {
    home();
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    std::fs::write(ws.join("AUTH.md"), AUTH).unwrap();
    let clean = Session::default();
    let assess = |action: Action, mode: PermissionMode| guard::assess(&action, mode, &clean, ws).decision;
    let write = |path: &str| Action::new(ActionKind::Write, "write_file", ws.join(path).to_string_lossy().into_owned());

    assert_eq!(assess(write("secrets/key.txt"), PermissionMode::Bypass), Decision::Deny);
    assert_eq!(
        assess(
            Action::new(ActionKind::Execute, "run", "git").with_detail("git   push origin main"),
            PermissionMode::Bypass
        ),
        Decision::Deny
    );
    assert_eq!(
        assess(Action::new(ActionKind::Connector, "gmail.send", "ada@example.com"), PermissionMode::Bypass),
        Decision::Deny
    );
    assert_eq!(assess(write("src/main.rs"), PermissionMode::Bypass), Decision::Ask);
    assert_eq!(assess(write("notes/a.md"), PermissionMode::Bypass), Decision::Allow);

    assert_eq!(assess(write("docs/guide.md"), PermissionMode::Manual), Decision::Ask);
    let file = authfile::load(ws).unwrap();
    assert!(!file.approved && file.widens());
    assert!(authfile::approve(ws, "0000").is_err());
    authfile::approve(ws, &file.fingerprint).unwrap();
    assert!(authfile::load(ws).unwrap().approved);
    assert_eq!(assess(write("docs/guide.md"), PermissionMode::Manual), Decision::Allow);
    assert_eq!(
        assess(Action::new(ActionKind::Network, "web_fetch", "https://docs.rs/serde"), PermissionMode::Manual),
        Decision::Allow
    );
    assert_eq!(
        assess(
            Action::new(ActionKind::Execute, "run", "cargo").with_detail("cargo test --all"),
            PermissionMode::Manual
        ),
        Decision::Allow
    );
    assert_eq!(
        assess(Action::new(ActionKind::Network, "web_fetch", "https://evil.example/"), PermissionMode::Manual),
        Decision::Ask
    );

    let mut tainted = Session::default();
    tainted.tainted_by.push(guard::Threat::PromptInjection);
    assert_eq!(guard::assess(&write("docs/guide.md"), PermissionMode::Manual, &tainted, ws).decision, Decision::Ask);
    assert_eq!(assess(write("docs/.env"), PermissionMode::Manual), Decision::Deny);

    std::fs::write(ws.join("AUTH.md"), format!("{AUTH}\n- path: everything/**\n")).unwrap();
    assert!(!authfile::load(ws).unwrap().approved);
    assert_eq!(assess(write("docs/guide.md"), PermissionMode::Manual), Decision::Ask);
    assert_eq!(assess(write("secrets/key.txt"), PermissionMode::Bypass), Decision::Deny);
    authfile::revoke(ws).unwrap();
}
