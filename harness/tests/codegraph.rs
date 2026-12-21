//! Tests of the project map: it answers questions, stays fresh with edits, is called locally, and never sends source
//! off the computer without approval.

use cascade_cli::codegraph::{self, Direction, Query};
use cascade_cli::tools::web::{self, Call};
use std::fs;
use std::path::Path;

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn project(root: &Path) {
    write(
        root,
        "src/upload.rs",
        "use crate::limits::max_size;\n\n/// Checks an uploaded file before it is stored.\npub fn check_upload(bytes: &[u8]) -> bool {\n    let text = \"call_me(\"; // not_a_call(\n    bytes.len() <= max_size() && scan(bytes)\n}\n\nfn scan(bytes: &[u8]) -> bool {\n    !bytes.is_empty()\n}\n\npub struct Store;\n\nimpl Store {\n    pub fn save(&self, bytes: &[u8]) -> bool {\n        check_upload(bytes)\n    }\n}\n",
    );
    write(root, "src/limits.rs", "pub fn max_size() -> usize {\n    1024\n}\n");
    write(
        root,
        "web/client.ts",
        "import { send } from './net';\n\nexport async function uploadFile(file: Blob): Promise<void> {\n  await send(file);\n}\n\nexport class Uploader {\n  start(file: Blob) {\n    return uploadFile(file);\n  }\n}\n\nexport const retry = async (n: number) => {\n  return n + 1;\n};\n",
    );
    write(
        root,
        "tools/report.py",
        "import os\n\nclass Report:\n    def render(self):\n        \"\"\"Render the report.\n  not_a_def()\n\"\"\"\n        return build_rows()\n\ndef build_rows():\n    return []\n",
    );
    write(root, "node_modules/lib/index.js", "export function hidden() {}\n");
    write(root, "generated/out.rs", "pub fn ignored_by_gitignore() {}\n");
    write(root, ".gitignore", "generated/\n");
    write(root, ".env", "SECRET=1\n");
}

#[test]
fn builds_a_map_and_answers_questions() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    project(ws);

    let fresh = codegraph::status(ws).unwrap();
    assert_eq!(fresh.files, 4, "vendor folders, ignored folders and secrets are left out");
    assert_eq!(fresh.added, 4);

    let hits = codegraph::find(ws, "where is an upload checked", 5).unwrap();
    assert_eq!(hits[0].node.name, "check_upload");
    assert_eq!(hits[0].node.path, "src/upload.rs");
    assert_eq!(hits[0].node.line, 4);
    assert_eq!(hits[0].node.end, 7);
    assert!(hits[0].node.doc.contains("uploaded file"));

    let api = codegraph::file_api(ws, "src\\upload.rs").unwrap();
    let names: Vec<&str> = api.symbols.iter().map(|s| s.qualified.as_str()).collect();
    assert_eq!(names, ["check_upload", "scan", "Store", "Store", "Store.save"]);
    assert_eq!(api.imports, ["use crate::limits::max_size;"]);

    let callers = codegraph::trace(ws, "check_upload", Direction::Callers, 2).unwrap();
    assert!(callers.edges.iter().any(|e| e.from == "Store.save" && e.to == "check_upload"));
    let callees = codegraph::trace(ws, "check_upload", Direction::Callees, 1).unwrap();
    let targets: Vec<&str> = callees.edges.iter().map(|e| e.to.as_str()).collect();
    assert!(targets.contains(&"max_size") && targets.contains(&"scan"));
    assert!(
        !targets.iter().any(|t| t.contains("call_me") || t.contains("not_a_call")),
        "strings and comments are not calls"
    );

    let ts = codegraph::file_api(ws, "web/client.ts").unwrap();
    let names: Vec<&str> = ts.symbols.iter().map(|s| s.qualified.as_str()).collect();
    assert_eq!(names, ["uploadFile", "Uploader", "Uploader.start", "retry"]);
    let start = codegraph::trace(ws, "Uploader.start", Direction::Callees, 1).unwrap();
    assert_eq!(start.edges[0].to, "uploadFile");

    let py = codegraph::file_api(ws, "tools/report.py").unwrap();
    let names: Vec<&str> = py.symbols.iter().map(|s| s.qualified.as_str()).collect();
    assert_eq!(names, ["Report", "Report.render", "build_rows"]);
    assert!(
        codegraph::trace(ws, "build_rows", Direction::Callers, 1)
            .unwrap()
            .edges
            .iter()
            .any(|e| e.from == "Report.render")
    );

    let found = codegraph::grep(ws, r"bytes\.len", 50).unwrap();
    assert_eq!(found.total, 1);
    assert_eq!(found.groups[0].symbol.as_deref(), Some("check_upload"));

    let map = codegraph::map(ws, 500).unwrap();
    assert!(map.contains("src/upload.rs") && map.contains("4 files"));

    let impact = codegraph::impact(ws, &["src/limits.rs".into()]).unwrap();
    assert!(impact.affected.iter().any(|a| a.node.name == "check_upload" && a.depth == 1));
    assert!(impact.affected.iter().any(|a| a.node.qualified == "Store.save" && a.depth == 2));

    let view = codegraph::view(ws, 100).unwrap();
    assert!(!view.edges.is_empty());
}

#[test]
fn stays_fresh_with_edits_on_disk() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    project(ws);
    codegraph::status(ws).unwrap();
    let again = codegraph::status(ws).unwrap();
    assert_eq!((again.added, again.changed, again.removed), (0, 0, 0));

    write(
        ws,
        "src/limits.rs",
        "pub fn max_size() -> usize {\n    limit_from_env()\n}\n\npub fn limit_from_env() -> usize {\n    2048\n}\n",
    );
    fs::remove_file(ws.join("tools/report.py")).unwrap();
    let fresh = codegraph::status(ws).unwrap();
    assert_eq!((fresh.changed, fresh.removed), (1, 1));
    let callees = codegraph::trace(ws, "max_size", Direction::Callees, 1).unwrap();
    assert_eq!(callees.edges[0].to, "limit_from_env");
    assert!(codegraph::find(ws, "report render", 5).unwrap().iter().all(|h| h.node.path != "tools/report.py"));
}

#[test]
fn the_assistant_calls_the_map_locally() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    project(ws);
    let parsed = web::parse(
        "Looking.\n<tool name=\"code_find\">{\"question\": \"upload check\"}</tool>\n<tool name=\"code_trace\">{\"symbol\": \"Store::save\", \"direction\": \"callees\"}</tool>\n<tool name=\"code_map\">{}</tool>",
    );
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    assert_eq!(parsed.calls.len(), 3);
    assert!(parsed.calls.iter().all(Call::is_local));
    let Call::Code { query: Query::Trace { depth, direction, .. } } = &parsed.calls[1] else { panic!("a trace call") };
    assert_eq!((*depth, *direction), (2, Direction::Callees));

    let answer =
        codegraph::answer(ws, &Query::Trace { symbol: "Store::save".into(), direction: Direction::Callees, depth: 1 })
            .unwrap();
    assert!(answer.contains("Store.save -> check_upload"));
    assert!(codegraph::validate(&Query::Grep { pattern: "(".into() }).is_err());
    assert!(
        codegraph::validate(&Query::Trace { symbol: "x".into(), direction: Direction::Callers, depth: 9 }).is_err()
    );

    cascade_cli::features::set(ws, "tool.code_graph", false).unwrap();
    assert!(codegraph::answer(ws, &Query::Map {}).is_err());
}

#[test]
fn source_is_never_sent_off_the_computer_without_approval() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    project(ws);
    let plugins = cascade_cli::extensions::builtin();
    let graph = plugins.iter().find(|p| p.name == "graph").unwrap();
    assert_eq!(graph.permissions, ["workspace.read"]);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let refused = runtime.block_on(codegraph::summarize(ws, Some("openai:gpt-test"), false, 5));
    assert!(refused.is_err());
    assert!(!ws.join(".cascade/graph/notes.json").exists());
}

/// Graft-style help: the likely code goes in before the first round, and edits report who depends on them.
#[test]
fn briefing_and_blast_radius() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    project(ws);
    let briefing = codegraph::briefing(ws, "where is the upload size limit checked", 2_000).unwrap();
    assert!(briefing.starts_with("<code_context>") && briefing.ends_with("</code_context>"), "{briefing}");
    assert!(briefing.contains("src/upload.rs") && briefing.contains("check_upload"), "{briefing}");
    assert!(briefing.len() <= 2_000 + "</code_context>".len());
    let blast = codegraph::blast_note(ws, &["src/limits.rs".to_string()]).unwrap();
    assert!(blast.contains("src/upload.rs") && blast.contains("check_upload"), "{blast}");
}
