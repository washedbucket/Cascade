//! Tests of app health and reloading: unclean exits are noticed, guarded steps turn panics into errors, and changed
//! files map to reload areas.

use cascade_cli::health::{self, Pressure};
use cascade_cli::reload::{self, Area};
use std::sync::{Arc, Mutex};

#[test]
fn unclean_exits_are_noticed_on_the_next_start() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    assert!(health::start(ws).unwrap().is_none());
    health::stop(ws);
    assert!(health::start(ws).unwrap().is_none());
    std::fs::write(
        ws.join(".cascade/running"),
        r#"{"pid":4000000000,"started":"2026-09-01T10:00:00Z","version":"0.1.0"}"#,
    )
    .unwrap();
    std::fs::write(
        ws.join(".cascade/last-panic"),
        r#"{"at":"2026-09-01T10:05:00Z","location":"src/engine/forward.rs:10","thread":"cascade-engine"}"#,
    )
    .unwrap();
    let unclean = health::start(ws).unwrap().expect("the dead run is reported");
    assert_eq!(unclean.last_panic.unwrap().location, "src/engine/forward.rs:10");
    health::clear_panic(ws);
    assert!(health::last_panic(ws).is_none());
}

#[test]
fn guarded_steps_turn_panics_into_errors() {
    let failed = health::guarded(|| -> anyhow::Result<u8> { panic!("boom") });
    assert!(failed.unwrap_err().to_string().contains("keeps running"));
    assert_eq!(health::guarded(|| Ok(7)).unwrap(), 7);
    assert_eq!(health::pressure_for(16 << 30, 8 << 30), Pressure::Normal);
    assert_eq!(health::pressure_for(16 << 30, 1 << 30), Pressure::High);
    assert_eq!(health::pressure_for(16 << 30, 256 << 20), Pressure::Critical);
    assert!(health::memory().total_bytes > 0);
}

#[test]
fn changed_files_map_to_reload_areas() {
    let ws = std::path::Path::new("/w");
    assert_eq!(reload::area_of(ws, &ws.join(".cascade/skills/a/SKILL.md")), Some(Area::Skills));
    assert_eq!(reload::area_of(ws, &ws.join("AUTH.md")), Some(Area::Authorization));
    assert_eq!(reload::area_of(ws, &ws.join(".cascade/se/lists/easylist")), Some(Area::FilterLists));
    assert_eq!(reload::area_of(ws, &ws.join("src/main.rs")), None);
}

#[test]
fn the_watcher_reports_changes_without_a_restart() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path().canonicalize().unwrap();
    let seen: Arc<Mutex<Vec<Area>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let _watcher = reload::watch(&ws, Arc::new(move |areas| sink.lock().unwrap().extend(areas))).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    cascade_cli::features::set(&ws, "search.maps", false).unwrap();
    std::fs::create_dir_all(ws.join(".cascade/skills/x")).unwrap();
    std::fs::write(ws.join(".cascade/skills/x/SKILL.md"), "---\nname: x\n---\nhi").unwrap();
    std::fs::write(ws.join("AUTH.md"), "# Deny\n- path: secret/**\n").unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let got = seen.lock().unwrap().clone();
        if [Area::Features, Area::Skills, Area::Authorization].iter().all(|a| got.contains(a)) {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "saw only {got:?}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
