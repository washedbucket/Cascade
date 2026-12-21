//! Tests of routines: next run times and events, validation and sealing, drafts forced to manual approval, and the
//! runtime parking risky steps.

use cascade_cli::config::PermissionMode;
use cascade_cli::routines::{self, Draft, Event, Notice, Step, Trigger, runtime::Runtime};
use chrono::{Duration, TimeZone, Utc, Weekday};
use serde_json::json;
use std::sync::{Arc, Mutex};

fn draft(trigger: Trigger, steps: Vec<Step>, mode: PermissionMode) -> Draft {
    Draft { name: "Test routine".into(), description: String::new(), trigger, steps, mode }
}

fn notify(title: &str) -> Step {
    Step::Notify { title: title.into(), body: "at {{date}} from {{event.source}}".into() }
}

#[test]
fn triggers_compute_the_next_time_and_match_events() {
    let now = Utc.with_ymd_and_hms(2026, 9, 25, 10, 0, 0).unwrap();
    let every = Trigger::Every { minutes: 30 };
    assert_eq!(every.next_after(now, None), Some(now));
    assert_eq!(every.next_after(now, Some(now - Duration::minutes(10))), Some(now + Duration::minutes(20)));
    assert_eq!(every.next_after(now, Some(now - Duration::minutes(40))), Some(now));
    let once = Trigger::Once { at: now + Duration::hours(1) };
    assert_eq!(once.next_after(now, None), Some(now + Duration::hours(1)));
    assert_eq!(once.next_after(now, Some(now)), None);
    let daily = Trigger::At { time: "07:30".into(), days: Vec::new() };
    let next = daily.next_after(now, None).unwrap();
    assert!(next > now && next - now <= Duration::hours(24));
    let weekly = Trigger::At { time: "07:30".into(), days: vec![Weekday::Mon] };
    let monday = weekly.next_after(now, None).unwrap().with_timezone(&chrono::Local);
    assert_eq!(chrono::Datelike::weekday(&monday), Weekday::Mon);

    assert!(Trigger::At { time: "25:00".into(), days: Vec::new() }.validate().is_err());
    assert!(Trigger::Every { minutes: 0 }.validate().is_err());
    assert!(Trigger::Event { source: "disk.format".into(), filter: None }.validate().is_err());
    Trigger::Event { source: "connector:github:issue".into(), filter: Some("*.md".into()) }.validate().unwrap();

    let files = Trigger::Event { source: "file.changed".into(), filter: Some("docs/*.md".into()) };
    assert!(files.matches(&Event::new("file.changed", "docs/readme.md", json!(null))));
    assert!(!files.matches(&Event::new("file.changed", "src/main.rs", json!(null))));
    assert!(!files.matches(&Event::new("file.created", "docs/readme.md", json!(null))));
    let connector = Trigger::Event { source: "connector".into(), filter: None };
    assert!(connector.matches(&Event::new("connector:github:issue", "x", json!(null))));
    assert!(routines::glob("*report*.PDF", "q3-Report-final.pdf"));
    assert!(!routines::glob("a?c", "abbc"));
}

#[test]
fn routines_are_validated_sealed_and_never_run_in_bypass() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    let daily = Trigger::At { time: "08:00".into(), days: Vec::new() };
    assert!(
        routines::create(ws, draft(daily.clone(), vec![notify("hi")], PermissionMode::Bypass), None, true).is_err()
    );
    assert!(routines::create(ws, draft(daily.clone(), Vec::new(), PermissionMode::Manual), None, true).is_err());
    assert!(
        routines::create(
            ws,
            draft(
                daily.clone(),
                vec![Step::Connector { connector: "nope".into(), ability: "x".into(), input: json!({}) }],
                PermissionMode::Manual
            ),
            None,
            true
        )
        .is_err()
    );
    let routine = routines::create(
        ws,
        draft(daily, vec![notify("Morning summary")], PermissionMode::Manual),
        Some("chat-1".into()),
        true,
    )
    .unwrap();
    assert_eq!(routines::list(ws).unwrap().len(), 1);
    assert_eq!(routines::get(ws, &routine.id).unwrap().chat.as_deref(), Some("chat-1"));
    let raw = std::fs::read(ws.join(".cascade").join("routines").join("routines.sealed")).unwrap();
    assert!(!raw.windows(15).any(|w| w == b"Morning summary"));
    assert!(!routines::set_enabled(ws, &routine.id, false).unwrap().enabled);
    assert!(
        routines::update(ws, &routine.id, |r| {
            r.mode = PermissionMode::Bypass;
            Ok(())
        })
        .is_err()
    );
    routines::delete(ws, &routine.id).unwrap();
    assert!(routines::list(ws).unwrap().is_empty());
    assert!(routines::delete(ws, &routine.id).is_err());
}

#[test]
fn model_drafts_are_parsed_and_forced_to_manual_approval() {
    let reply = "Sure! {\"name\": \"Standup reminder\", \"trigger\": {\"type\": \"at\", \"time\": \"09:00\", \"days\": [\"Mon\", \"Tue\"]}, \"steps\": [{\"type\": \"notify\", \"title\": \"Standup\", \"body\": \"in 5 minutes\"}], \"mode\": \"Bypass\"} done";
    let parsed = routines::parse_draft(reply).unwrap();
    assert_eq!(parsed.name, "Standup reminder");
    assert_eq!(parsed.mode, PermissionMode::Manual);
    assert!(routines::parse_draft("no json here").is_err());
    let mut values = std::collections::BTreeMap::new();
    values.insert("answer".to_string(), "42".to_string());
    assert_eq!(routines::render("x {{ answer }} {{missing}} {{", &values), "x 42  {{");
    let mut recent = Vec::new();
    for _ in 0..routines::MAX_RUNS_PER_HOUR {
        assert!(routines::allowed_rate(&mut recent));
    }
    assert!(!routines::allowed_rate(&mut recent));
}

async fn wait_for<F: Fn(&[Notice]) -> bool>(notices: &Arc<Mutex<Vec<Notice>>>, check: F) -> bool {
    for _ in 0..100 {
        if check(&notices.lock().unwrap()) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn the_runtime_sleeps_until_due_reacts_to_events_and_parks_risky_steps() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    let notices: Arc<Mutex<Vec<Notice>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = notices.clone();
    let runtime = Runtime::start(ws, Some(Arc::new(move |notice| sink.lock().unwrap().push(notice))));

    let soon = routines::create(
        ws,
        draft(
            Trigger::Once { at: Utc::now() + Duration::milliseconds(800) },
            vec![notify("Scheduled")],
            PermissionMode::Manual,
        ),
        None,
        true,
    )
    .unwrap();
    runtime.reload();
    assert!(
        wait_for(&notices, |n| n.iter().any(|x| matches!(x, Notice::Notify { title, .. } if title == "Scheduled")))
            .await
    );
    assert!(!routines::get(ws, &soon.id).unwrap().enabled);

    cascade_cli::connectors::enable(ws, "files", &["write".into()]).unwrap();
    let write = Step::Connector {
        connector: "files".into(),
        ability: "write".into(),
        input: json!({ "path": "inbox/{{event.subject}}.txt", "content": "from {{event.source}}" }),
    };
    routines::create(
        ws,
        draft(
            Trigger::Event { source: "webhook".into(), filter: Some("order-*".into()) },
            vec![write.clone(), notify("Saved")],
            PermissionMode::AutoAcceptEdits,
        ),
        None,
        true,
    )
    .unwrap();
    runtime.emit(Event::new("webhook", "invoice-1", json!({})));
    runtime.emit(Event::new("webhook", "order-7", json!({ "total": 3 })));
    assert!(
        wait_for(&notices, |n| n.iter().any(|x| matches!(x, Notice::Notify { title, .. } if title == "Saved"))).await
    );
    assert_eq!(std::fs::read_to_string(ws.join("inbox").join("order-7.txt")).unwrap(), "from webhook");
    assert!(!ws.join("inbox").join("invoice-1.txt").exists());

    routines::create(
        ws,
        draft(
            Trigger::Event { source: "chat.message".into(), filter: None },
            vec![write, notify("Never")],
            PermissionMode::Manual,
        ),
        None,
        true,
    )
    .unwrap();
    runtime.emit(Event::new("chat.message", "note", json!({})));
    assert!(wait_for(&notices, |n| n.iter().any(|x| matches!(x, Notice::Approval { .. }))).await);
    assert!(!notices.lock().unwrap().iter().any(|x| matches!(x, Notice::Notify { title, .. } if title == "Never")));

    let runs = routines::runs(ws, None, 10).unwrap();
    assert!(runs.len() >= 3);
    assert!(runs.iter().any(|r| r.steps.iter().any(|s| s.approval.is_some())));
    cascade_cli::security::guard::set_lockdown(ws, true).unwrap();
    let blocked = routines::create(
        ws,
        draft(
            Trigger::Event { source: "app.idle".into(), filter: None },
            vec![notify("Blocked")],
            PermissionMode::Manual,
        ),
        None,
        true,
    )
    .unwrap();
    runtime.run_now(&blocked.id).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!notices.lock().unwrap().iter().any(|x| matches!(x, Notice::Notify { title, .. } if title == "Blocked")));
    cascade_cli::security::guard::set_lockdown(ws, false).unwrap();
    runtime.stop();
}
