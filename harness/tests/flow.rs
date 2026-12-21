//! Tests of flows: validation, template substitution, dependency order, failing nodes, and file nodes kept inside the
//! workspace.

use cascade_cli::config::{self, PermissionMode};
use cascade_cli::flow::{self, Capability, TriggerKind, exec};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

fn write_flow(workspace: &Path, name: &str, body: &str) {
    let dir = flow::directory(workspace);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("{name}.yaml")), body).unwrap();
}

fn allow_writes(workspace: &Path) {
    let mut cfg = config::load(workspace).unwrap();
    cfg.permissions = PermissionMode::AutoAcceptEdits;
    config::save(workspace, &cfg).unwrap();
}

#[test]
fn valid_flow_loads_with_declared_capabilities() {
    let dir = extras::tmp::tempdir().unwrap();
    write_flow(
        dir.path(),
        "report",
        "name: report\ndescription: build a report\nnodes:\n  - id: body\n    kind: text.template\n    with:\n      text: \"run at {{ now.date }}\"\n  - id: save\n    kind: file.write\n    needs: [body]\n    with:\n      path: out/report.md\n      content: \"{{ body.text }}\"\n",
    );
    let loaded = flow::load(dir.path(), "report").unwrap();
    assert_eq!(loaded.nodes.len(), 2);
    assert_eq!(loaded.trigger.kind, TriggerKind::Manual);
    let capabilities = flow::capabilities(&loaded);
    assert!(capabilities.contains(&Capability::WorkspaceWrite));
    let sequence = flow::order(&loaded).unwrap();
    assert_eq!(sequence, vec![0, 1]);
}

#[test]
fn invalid_flows_are_rejected() {
    let dir = extras::tmp::tempdir().unwrap();
    let cases = [
        (
            "cycle",
            "name: cycle\nnodes:\n  - id: a\n    kind: text.template\n    needs: [b]\n    with: { text: x }\n  - id: b\n    kind: text.template\n    needs: [a]\n    with: { text: y }\n",
        ),
        (
            "unknown-need",
            "name: unknown-need\nnodes:\n  - id: a\n    kind: text.template\n    needs: [missing]\n    with: { text: x }\n",
        ),
        (
            "duplicate",
            "name: duplicate\nnodes:\n  - id: a\n    kind: text.template\n    with: { text: x }\n  - id: a\n    kind: text.template\n    with: { text: y }\n",
        ),
        ("bad-kind", "name: bad-kind\nnodes:\n  - id: a\n    kind: shell.eval\n    with: { argv: id }\n"),
        ("empty", "name: empty\nnodes: []\n"),
        (
            "bad-schedule",
            "name: bad-schedule\ntrigger:\n  kind: schedule\nnodes:\n  - id: a\n    kind: text.template\n    with: { text: x }\n",
        ),
        (
            "self-need",
            "name: self-need\nnodes:\n  - id: a\n    kind: text.template\n    needs: [a]\n    with: { text: x }\n",
        ),
    ];
    for (name, body) in cases {
        write_flow(dir.path(), name, body);
        assert!(flow::load(dir.path(), name).is_err(), "{name} must be rejected");
    }
    assert!(flow::load(dir.path(), "../escape").is_err());
    assert!(flow::load(dir.path(), "missing").is_err());
}

#[test]
fn templates_only_substitute_known_keys() {
    let mut values = BTreeMap::new();
    values.insert("a.text".to_string(), "hello".to_string());
    assert_eq!(flow::render("x {{ a.text }} y", &values).unwrap(), "x hello y");
    assert_eq!(flow::render("no placeholders", &values).unwrap(), "no placeholders");
    assert!(flow::render("{{ missing }}", &values).is_err());
    assert!(flow::render("{{ a.text", &values).is_err());
    assert!(flow::render("{{ }}", &values).is_err());
    assert!(flow::render("{{ a.text | system('rm -rf /') }}", &values).is_err());
}

#[tokio::test]
async fn flow_runs_nodes_in_dependency_order_and_passes_outputs() {
    let dir = extras::tmp::tempdir().unwrap();
    allow_writes(dir.path());
    fs::write(dir.path().join("input.json"), "{\"items\":[{\"title\":\"first\"}]}").unwrap();
    write_flow(
        dir.path(),
        "pipeline",
        "name: pipeline\nnodes:\n  - id: save\n    kind: file.write\n    needs: [title]\n    with:\n      path: out.txt\n      content: \"title={{ title.text }}\"\n  - id: read\n    kind: file.read\n    with:\n      path: input.json\n  - id: title\n    kind: json.extract\n    needs: [read]\n    with:\n      json: \"{{ read.text }}\"\n      pointer: /items/0/title\n",
    );
    let loaded = flow::load(dir.path(), "pipeline").unwrap();
    let run = exec::run(dir.path(), &loaded, None).await.unwrap();
    assert!(run.ok, "{run:?}");
    assert_eq!(run.nodes.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), vec!["read", "title", "save"]);
    assert_eq!(fs::read_to_string(dir.path().join("out.txt")).unwrap(), "title=first");
    flow::save_run(dir.path(), &run).unwrap();
    assert_eq!(flow::runs(dir.path(), 10).unwrap().len(), 1);
}

#[tokio::test]
async fn a_failing_node_stops_the_flow_and_is_recorded() {
    let dir = extras::tmp::tempdir().unwrap();
    allow_writes(dir.path());
    write_flow(
        dir.path(),
        "broken",
        "name: broken\nnodes:\n  - id: read\n    kind: file.read\n    with:\n      path: does-not-exist.txt\n  - id: save\n    kind: file.write\n    needs: [read]\n    with:\n      path: out.txt\n      content: \"{{ read.text }}\"\n",
    );
    let loaded = flow::load(dir.path(), "broken").unwrap();
    let run = exec::run(dir.path(), &loaded, None).await.unwrap();
    assert!(!run.ok);
    assert_eq!(run.nodes.len(), 1);
    assert!(run.nodes[0].error.is_some());
    assert!(!dir.path().join("out.txt").exists());
}

#[tokio::test]
async fn file_nodes_cannot_escape_the_workspace() {
    let dir = extras::tmp::tempdir().unwrap();
    allow_writes(dir.path());
    write_flow(
        dir.path(),
        "escape",
        "name: escape\nnodes:\n  - id: save\n    kind: file.write\n    with:\n      path: ../escaped.txt\n      content: nope\n",
    );
    let loaded = flow::load(dir.path(), "escape").unwrap();
    let run = exec::run(dir.path(), &loaded, None).await.unwrap();
    assert!(!run.ok);
    assert!(run.nodes[0].error.as_ref().unwrap().contains("outside workspace"));
}

#[tokio::test]
async fn permission_mode_gates_writes_and_execution() {
    let dir = extras::tmp::tempdir().unwrap();
    write_flow(
        dir.path(),
        "writer",
        "name: writer\nnodes:\n  - id: save\n    kind: file.write\n    with:\n      path: out.txt\n      content: hello\n",
    );
    let loaded = flow::load(dir.path(), "writer").unwrap();
    let denied = format!("{:#}", exec::run(dir.path(), &loaded, None).await.unwrap_err());
    assert!(denied.contains("permission"), "{denied}");

    write_flow(
        dir.path(),
        "runner",
        "name: runner\nnodes:\n  - id: exec\n    kind: shell.run\n    with:\n      argv: git status\n",
    );
    let loaded = flow::load(dir.path(), "runner").unwrap();
    let denied = format!("{:#}", exec::run(dir.path(), &loaded, None).await.unwrap_err());
    assert!(denied.contains("permission") || denied.contains("sandbox"), "{denied}");
}

#[tokio::test]
async fn network_nodes_are_refused_while_the_policy_denies() {
    let dir = extras::tmp::tempdir().unwrap();
    write_flow(
        dir.path(),
        "fetch",
        "name: fetch\nnodes:\n  - id: get\n    kind: http.request\n    with:\n      url: https://example.com/data.json\n",
    );
    let loaded = flow::load(dir.path(), "fetch").unwrap();
    let denied = format!("{:#}", exec::run(dir.path(), &loaded, None).await.unwrap_err());
    assert!(denied.contains("network"), "{denied}");
}

#[test]
fn scheduled_flows_become_due_after_their_interval() {
    let dir = extras::tmp::tempdir().unwrap();
    write_flow(
        dir.path(),
        "hourly",
        "name: hourly\ntrigger:\n  kind: schedule\n  every_minutes: 60\nnodes:\n  - id: note\n    kind: text.template\n    with:\n      text: tick\n",
    );
    let now = chrono::Utc::now();
    assert_eq!(flow::due_flows(dir.path(), now).unwrap(), vec!["hourly".to_string()]);
    flow::mark_ran(dir.path(), "hourly", now).unwrap();
    assert!(flow::due_flows(dir.path(), now).unwrap().is_empty());
    assert_eq!(flow::due_flows(dir.path(), now + chrono::Duration::minutes(61)).unwrap(), vec!["hourly".to_string()]);
}

#[test]
fn comparisons_cover_text_and_numeric_forms() {
    use flow::Comparison;
    assert!(Comparison::parse("equals").unwrap().evaluate("a", "a"));
    assert!(Comparison::parse("not-equals").unwrap().evaluate("a", "b"));
    assert!(Comparison::parse("contains").unwrap().evaluate("alpha beta", "beta"));
    assert!(Comparison::parse("starts-with").unwrap().evaluate("alpha", "alp"));
    assert!(Comparison::parse("empty").unwrap().evaluate("   ", ""));
    assert!(Comparison::parse("not-empty").unwrap().evaluate("x", ""));
    assert!(Comparison::parse("greater-than").unwrap().evaluate("10", "9"));
    assert!(!Comparison::parse("less-than").unwrap().evaluate("10", "9"));
    assert!(Comparison::parse("greater-than").unwrap().evaluate("beta", "alpha"));
    assert!(Comparison::parse("unknown").is_none());
}

#[tokio::test]
async fn branches_run_only_the_selected_side() {
    let dir = extras::tmp::tempdir().unwrap();
    allow_writes(dir.path());
    write_flow(
        dir.path(),
        "branching",
        "name: branching\nnodes:\n  - id: source\n    kind: text.template\n    with:\n      text: ship\n  - id: gate\n    kind: logic.if\n    needs: [source]\n    with:\n      left: \"{{ source.text }}\"\n      operator: equals\n      right: ship\n  - id: yes-path\n    kind: file.write\n    needs: [gate]\n    branch: true\n    with:\n      path: shipped.txt\n      content: done\n  - id: no-path\n    kind: file.write\n    needs: [gate]\n    branch: false\n    with:\n      path: held.txt\n      content: waiting\n  - id: after\n    kind: file.write\n    needs: [no-path]\n    with:\n      path: after.txt\n      content: unreachable\n",
    );
    let loaded = flow::load(dir.path(), "branching").unwrap();
    let run = exec::run(dir.path(), &loaded, None).await.unwrap();
    assert!(run.ok, "{run:?}");
    let states: Vec<(&str, bool)> = run.nodes.iter().map(|node| (node.id.as_str(), node.skipped)).collect();
    assert_eq!(
        states,
        vec![("source", false), ("gate", false), ("yes-path", false), ("no-path", true), ("after", true)]
    );
    assert!(dir.path().join("shipped.txt").exists());
    assert!(!dir.path().join("held.txt").exists());
    assert!(!dir.path().join("after.txt").exists());
}

#[tokio::test]
async fn set_fields_become_named_outputs() {
    let dir = extras::tmp::tempdir().unwrap();
    allow_writes(dir.path());
    write_flow(
        dir.path(),
        "mapping",
        "name: mapping\nnodes:\n  - id: fields\n    kind: data.set\n    with:\n      title: \"Report for {{ now.date }}\"\n      owner: cascade\n  - id: save\n    kind: file.write\n    needs: [fields]\n    with:\n      path: out.txt\n      content: \"{{ fields.title }} by {{ fields.owner }}\"\n",
    );
    let loaded = flow::load(dir.path(), "mapping").unwrap();
    let run = exec::run(dir.path(), &loaded, None).await.unwrap();
    assert!(run.ok, "{run:?}");
    let written = fs::read_to_string(dir.path().join("out.txt")).unwrap();
    assert!(written.ends_with(" by cascade"), "{written}");
    assert!(written.starts_with("Report for 20"), "{written}");
}

#[test]
fn invalid_branch_and_field_declarations_are_rejected() {
    let dir = extras::tmp::tempdir().unwrap();
    let cases = [
        (
            "stray-branch",
            "name: stray-branch\nnodes:\n  - id: a\n    kind: text.template\n    with: { text: x }\n  - id: b\n    kind: text.template\n    needs: [a]\n    branch: true\n    with: { text: y }\n",
        ),
        (
            "bad-operator",
            "name: bad-operator\nnodes:\n  - id: a\n    kind: logic.if\n    with: { left: x, operator: regex, right: y }\n",
        ),
        ("no-left", "name: no-left\nnodes:\n  - id: a\n    kind: logic.if\n    with: { operator: equals, right: y }\n"),
        ("empty-set", "name: empty-set\nnodes:\n  - id: a\n    kind: data.set\n    with: {}\n"),
        ("bad-field", "name: bad-field\nnodes:\n  - id: a\n    kind: data.set\n    with: { \"Not A Field\": x }\n"),
    ];
    for (name, body) in cases {
        write_flow(dir.path(), name, body);
        assert!(flow::load(dir.path(), name).is_err(), "{name} must be rejected");
    }
}

#[test]
fn saving_a_flow_round_trips_through_the_workspace() {
    let dir = extras::tmp::tempdir().unwrap();
    let mut with = BTreeMap::new();
    with.insert("text".to_string(), "hello".to_string());
    let value = flow::Flow {
        name: "editor-made".to_string(),
        description: "built in the editor".to_string(),
        trigger: flow::Trigger { kind: TriggerKind::Schedule, every_minutes: Some(30) },
        nodes: vec![flow::Node {
            id: "start".to_string(),
            kind: "text.template".to_string(),
            needs: Vec::new(),
            with,
            position: Some(flow::Position { x: 120.0, y: 64.0 }),
            branch: None,
        }],
    };
    let path = flow::save(dir.path(), &value).unwrap();
    assert!(path.exists());
    let reloaded = flow::load(dir.path(), "editor-made").unwrap();
    assert_eq!(reloaded.description, "built in the editor");
    assert_eq!(reloaded.trigger.every_minutes, Some(30));
    assert_eq!(reloaded.nodes[0].position.map(|p| (p.x, p.y)), Some((120.0, 64.0)));
    assert_eq!(flow::list(dir.path()).len(), 1);

    let mut broken = value.clone();
    broken.name = "Not Valid".to_string();
    assert!(flow::save(dir.path(), &broken).is_err());

    flow::remove(dir.path(), "editor-made").unwrap();
    assert!(flow::load(dir.path(), "editor-made").is_err());
    assert!(flow::remove(dir.path(), "editor-made").is_err());
    assert!(flow::remove(dir.path(), "../escape").is_err());
}

#[test]
fn the_editor_payload_deserializes_and_validates() {
    let payload = r#"{
      "name": "daily-brief",
      "description": "Fetch and summarize",
      "trigger": { "kind": "manual", "every_minutes": null },
      "nodes": [
        { "id": "fetch", "kind": "http.request", "needs": [], "with": { "url": "https://example.com/feed.json", "method": "GET" }, "position": { "x": 40, "y": 32 } },
        { "id": "gate", "kind": "logic.if", "needs": ["fetch"], "with": { "left": "{{ fetch.body }}", "operator": "not-empty", "right": "" }, "position": { "x": 300, "y": 32 } },
        { "id": "write-brief", "kind": "file.write", "needs": ["gate"], "branch": false, "with": { "path": "brief.md", "content": "{{ gate.value }}" }, "position": { "x": 560, "y": 32 } }
      ]
    }"#;
    let parsed: flow::Flow = serde_json::from_str(payload).unwrap();
    flow::validate(&parsed).unwrap();
    assert_eq!(parsed.nodes[2].branch, Some(false));
    assert_eq!(parsed.nodes[0].position.map(|p| p.x), Some(40.0));
    assert_eq!(flow::order(&parsed).unwrap(), vec![0, 1, 2]);

    let dir = extras::tmp::tempdir().unwrap();
    flow::save(dir.path(), &parsed).unwrap();
    let reloaded = flow::load(dir.path(), "daily-brief").unwrap();
    let round_tripped = serde_json::to_value(&reloaded).unwrap();
    assert_eq!(round_tripped["nodes"][2]["branch"], serde_json::json!(false));
    assert!(round_tripped["nodes"][0].get("branch").is_none());
}
