//! Tests of diffs and file changes: minimal line diffs, changes since a restore point, and rewinding a chat with its
//! files.

use cascade_cli::changes::{self, Kind, Status};
use cascade_cli::security::restore;
use cascade_cli::session;
use std::path::PathBuf;

fn apply(old: &str, lines: &[changes::Line]) -> (String, String) {
    let before: Vec<&str> = lines.iter().filter(|l| l.kind != Kind::Added).map(|l| l.text.as_str()).collect();
    let after: Vec<&str> = lines.iter().filter(|l| l.kind != Kind::Removed).map(|l| l.text.as_str()).collect();
    let _ = old;
    (before.join("\n"), after.join("\n"))
}

#[test]
fn line_diffs_are_minimal_and_reconstruct_both_sides() {
    let old = "fn main() {\n    let a = 1;\n    let b = 2;\n    println!(\"{a}\");\n}";
    let new = "fn main() {\n    let a = 1;\n    let c = 3;\n    println!(\"{a}\");\n    println!(\"{c}\");\n}";
    let lines = changes::diff(old, new);
    assert_eq!(apply(old, &lines), (old.to_string(), new.to_string()));
    assert_eq!(lines.iter().filter(|l| l.kind == Kind::Added).count(), 2);
    assert_eq!(lines.iter().filter(|l| l.kind == Kind::Removed).count(), 1);
    let removed = lines.iter().find(|l| l.kind == Kind::Removed).unwrap();
    assert_eq!((removed.text.as_str(), removed.old, removed.new), ("    let b = 2;", Some(3), None));

    for (a, b) in [
        ("", "x\ny"),
        ("x\ny", ""),
        ("a\nb\nc", "a\nb\nc"),
        ("a\nb\nc\nd\ne", "e\nd\nc\nb\na"),
        ("1\n2\n3\n4\n5\n6\n7\n8", "1\n2\nX\n4\n5\nY\n7\n8\n9"),
    ] {
        let lines = changes::diff(a, b);
        assert_eq!(apply(a, &lines), (a.to_string(), b.to_string()), "{a:?} -> {b:?}");
    }
    let unified = changes::unified("src/main.rs", &changes::diff(old, new));
    assert!(unified.starts_with("--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1,5 +1,6 @@"), "{unified}");
    assert!(unified.contains("\n-    let b = 2;\n+    let c = 3;\n"));

    let big_old: String = (0..3000).map(|i| format!("line {i}\n")).collect();
    let big_new = big_old.replace("line 1500\n", "changed\n");
    let lines = changes::diff(&big_old, &big_new);
    let hunks = changes::hunks(&lines, 3);
    assert_eq!(hunks.len(), 1);
    assert_eq!(hunks[0].lines.len(), 8);
    assert_eq!(hunks[0].old_start, 1498);
}

#[test]
fn file_changes_since_a_restore_point_are_summarized() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    std::fs::write(ws.join("keep.txt"), "same").unwrap();
    std::fs::write(ws.join("edit.rs"), "a\nb\nc\n").unwrap();
    std::fs::write(ws.join("gone.md"), "bye\n").unwrap();
    std::fs::write(ws.join("blob.bin"), [0u8, 1, 2]).unwrap();
    let targets: Vec<PathBuf> =
        ["keep.txt", "edit.rs", "gone.md", "new.rs", "blob.bin"].iter().map(PathBuf::from).collect();
    let point = restore::create(ws, "turn", &targets, None).unwrap();
    std::fs::write(ws.join("edit.rs"), "a\nB\nc\nd\n").unwrap();
    std::fs::remove_file(ws.join("gone.md")).unwrap();
    std::fs::write(ws.join("new.rs"), "fn x() {}\nfn y() {}\n").unwrap();
    std::fs::write(ws.join("blob.bin"), [0u8, 9, 9]).unwrap();

    let found = changes::since(ws, &point.id).unwrap();
    let status = |path: &str| found.iter().find(|c| c.path == path).map(|c| c.status);
    assert_eq!(status("keep.txt"), None);
    assert_eq!(status("edit.rs"), Some(Status::Changed));
    assert_eq!(status("gone.md"), Some(Status::Deleted));
    assert_eq!(status("new.rs"), Some(Status::Created));
    assert!(found.iter().find(|c| c.path == "blob.bin").unwrap().binary);
    let edit = found.iter().find(|c| c.path == "edit.rs").unwrap();
    assert_eq!((edit.added, edit.removed), (2, 1));
    let summary = changes::summarize(&found);
    assert_eq!(summary.created, vec!["new.rs".to_string()]);
    assert_eq!(summary.deleted, vec!["gone.md".to_string()]);
    assert_eq!((summary.added, summary.removed), (4, 2));
}

#[test]
fn rewinding_drops_later_messages_and_restores_their_files() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    std::fs::write(ws.join("notes.md"), "v1").unwrap();
    let mut chat = session::new("New chat", None, "code");
    session::append(&mut chat, "user", "first");
    session::append(&mut chat, "assistant", "ok");
    session::save(ws, &chat).unwrap();

    session::update(ws, &chat.id, |s| session::append(s, "user", "rewrite notes")).unwrap();
    let point = restore::create(ws, "turn 2", &[PathBuf::from("notes.md"), PathBuf::from("extra.md")], None).unwrap();
    std::fs::write(ws.join("notes.md"), "v2").unwrap();
    std::fs::write(ws.join("extra.md"), "new").unwrap();
    session::update(ws, &chat.id, |s| session::append(s, "assistant", "done")).unwrap();
    session::attach_restore_point(ws, &chat.id, &point.id).unwrap();

    assert!(session::rewind(ws, &chat.id, 1, true).is_err());
    assert!(session::rewind(ws, &chat.id, 9, true).is_err());
    let rewound = session::rewind(ws, &chat.id, 2, true).unwrap();
    assert_eq!(rewound.prompt, "rewrite notes");
    assert_eq!(rewound.removed_messages, 2);
    assert_eq!(rewound.session.messages.len(), 2);
    assert_eq!(std::fs::read_to_string(ws.join("notes.md")).unwrap(), "v1");
    assert!(!ws.join("extra.md").exists());
    assert_eq!(rewound.restored, vec!["extra.md".to_string(), "notes.md".to_string()]);
    restore::restore(ws, &rewound.undo_points[0]).unwrap();
    assert_eq!(std::fs::read_to_string(ws.join("notes.md")).unwrap(), "v2");
}
