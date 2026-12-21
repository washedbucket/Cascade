//! Tests of the built-in mini agent: reply parsing, the calculator, the learned vocabulary, generated episodes,
//! workspace limits on its tools, and a model trained from data alone running the loop in the engine.

use cascade_cli::engine::gguf::Gguf;
use cascade_cli::engine::model::LoadedModel;
use cascade_cli::engine::tokenizer::Tokenizer;
use cascade_cli::train::agent::{self, Action, Allow, Executor, Tools, calculate, parse};
use cascade_cli::train::{Blueprint, CreateJob, Schedule, vocab};
use std::sync::atomic::AtomicBool;

fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cascade-agent-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn replies_parse_into_one_command_with_a_multi_line_argument() {
    let action = parse("THOUGHT: write it\nCOMMAND: write_file\nARG: notes.txt\nline one\nline two");
    assert_eq!(
        action,
        Action {
            thought: "write it".into(),
            command: "write_file".into(),
            arg: "notes.txt\nline one\nline two".into()
        }
    );
    let plain = parse("Hello there");
    assert_eq!((plain.command.as_str(), plain.arg.as_str()), ("done", "Hello there"));
}

#[test]
fn the_calculator_follows_precedence_and_refuses_bad_input() {
    assert_eq!(calculate("2 + 3 * 4").unwrap(), 14.0);
    assert_eq!(calculate("(2 + 3) * 4").unwrap(), 20.0);
    assert_eq!(calculate("2 ^ 3 ^ 2").unwrap(), 512.0);
    assert_eq!(calculate("-4 + 10 % 3").unwrap(), -3.0);
    assert_eq!(calculate("1,000 / 8").unwrap(), 125.0);
    assert!(calculate("1 / 0").is_err());
    assert!(calculate("2 +").is_err());
    assert!(calculate("import os").is_err());
    assert!(calculate(&"(".repeat(100)).is_err());
}

#[test]
fn a_learned_vocabulary_round_trips_text_and_keeps_chat_markers_whole() {
    let texts: Vec<String> =
        (0..50).map(|i| format!("the agent reads notes.txt and writes report {i} with the calculator")).collect();
    let keys = vocab::learn(&texts, 400).unwrap();
    let gguf = Gguf {
        version: 3,
        alignment: 32,
        metadata: keys.into_iter().collect(),
        tensors: Vec::new(),
        data_offset: 0,
        file_bytes: 0,
    };
    let tokenizer = Tokenizer::from_gguf(&gguf).unwrap();
    assert!(tokenizer.vocab_size() <= 400 && tokenizer.vocab_size() > 300);
    let text = "the agent writes report 7 — ünïcödé too";
    let ids = tokenizer.encode(text, false);
    assert_eq!(tokenizer.decode(&ids), text);
    assert!(ids.len() < text.len(), "merges should make common words shorter than their bytes");
    let marked = tokenizer.encode("<|im_start|>user\nhi<|im_end|>", false);
    assert_eq!(marked.first().copied(), tokenizer.token_id("<|im_start|>"));
    assert_eq!(marked.last().copied(), tokenizer.token_id("<|im_end|>"));
    assert_eq!(tokenizer.eos(), tokenizer.token_id("<|im_end|>"));
}

#[test]
fn generated_episodes_always_end_in_done_and_use_known_commands() {
    let dir = temp("data");
    let path = dir.join("data.jsonl");
    assert_eq!(agent::write_dataset(&path, 300, 9, None).unwrap(), 300);
    for line in std::fs::read_to_string(&path).unwrap().lines() {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        let messages = value["messages"].as_array().unwrap();
        assert_eq!(messages[0]["role"], "system");
        let replies: Vec<Action> = messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .map(|m| parse(m["content"].as_str().unwrap()))
            .collect();
        assert_eq!(replies.last().unwrap().command, "done");
        assert!(replies.iter().all(|a| agent::COMMANDS.contains(&a.command.as_str())));
        for a in &replies {
            if a.command == "calculate" {
                calculate(&a.arg).unwrap();
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tools_stay_inside_the_workspace_and_need_permission_to_change_it() {
    let dir = temp("tools");
    std::fs::write(dir.join("todo.md"), "buy milk").unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let mut asked = Vec::new();
    let mut confirm = |command: &str, _: &str| {
        asked.push(command.to_string());
        true
    };
    let mut notes = Vec::new();
    {
        let mut tools = Tools {
            workspace: dir.clone(),
            allow: Allow::default(),
            confirm: &mut confirm,
            runtime: runtime.handle().clone(),
        };
        assert_eq!(tools.run("read_file", "todo.md", &mut notes).unwrap(), "buy milk");
        assert_eq!(tools.run("list_files", ".", &mut notes).unwrap(), "todo.md");
        assert_eq!(tools.run("calculate", "6 * 7", &mut notes).unwrap(), "42");
        assert!(tools.run("read_file", "../outside.txt", &mut notes).is_err());
        assert!(tools.run("write_file", "a.txt\nhello", &mut notes).is_err(), "writing must be allowed first");
        assert!(tools.run("run_command", "ls", &mut notes).is_err(), "programs must be allowed first");
        assert!(tools.run("web_search", "cascade", &mut notes).is_err(), "the web must be allowed first");
        tools.allow.write = true;
        assert_eq!(tools.run("write_file", "out/a.txt\nhello", &mut notes).unwrap(), "wrote 5 bytes to out/a.txt");
        assert!(
            tools.run("write_file", "The answer is written.", &mut notes).is_err(),
            "a path alone is not a file to write"
        );
        tools.allow.run = true;
        assert!(tools.run("run_command", "sh -c ls", &mut notes).is_err(), "shells stay refused");
        assert_eq!(tools.run("remember", "user likes tea", &mut notes).unwrap(), "noted");
    }
    assert_eq!(std::fs::read_to_string(dir.join("out/a.txt")).unwrap(), "hello");
    assert_eq!(asked, vec!["write_file"]);
    assert_eq!(notes, vec!["user likes tea"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_model_trained_from_data_alone_opens_in_the_engine_and_runs_the_loop() {
    let dir = temp("train");
    let data = dir.join("data.jsonl");
    agent::write_dataset(&data, 40, 3, None).unwrap();
    let output = dir.join("mini.gguf");
    let blueprint = Blueprint {
        name: "mini-test".into(),
        width: 32,
        layers: 1,
        heads: 2,
        heads_kv: 1,
        feed_forward: 64,
        context: 512,
        tie_embeddings: true,
        ..Blueprint::default()
    };
    let mut metadata = std::collections::BTreeMap::new();
    metadata.insert("cascade.agent.system".to_string(), agent::SYSTEM.to_string());
    let job = CreateJob {
        blueprint,
        tokenizer: std::path::PathBuf::new(),
        data,
        output: output.clone(),
        vocab: 320,
        metadata,
        schedule: Schedule { epochs: 1, max_len: 384, accumulate: 8, learning_rate: 3e-3, ..Schedule::default() },
    };
    let mut losses = Vec::new();
    cascade_cli::train::create(&job, &AtomicBool::new(false), &mut |p| losses.push(p.loss)).unwrap();
    assert!(losses.iter().all(|l| l.is_finite()));
    let model = LoadedModel::open(&output).unwrap();
    assert_eq!(model.agent_system.as_deref(), Some(agent::SYSTEM));
    assert_eq!(model.tokenizer.vocab_size(), model.config.vocab);

    struct Echo(usize);
    impl Executor for Echo {
        fn run(&mut self, command: &str, _: &str, _: &mut Vec<String>) -> anyhow::Result<String> {
            self.0 += 1;
            Ok(format!("ran {command}"))
        }
    }
    let mut echo = Echo(0);
    let mut seen = 0;
    let options = agent::RunOptions { max_steps: 3, max_tokens: 24, context: 512, ..agent::RunOptions::default() };
    let outcome = agent::run(&model, "What is 2 + 2?", &options, &mut echo, &mut |_| seen += 1).unwrap();
    assert_eq!(seen, outcome.turns.len());
    assert!(outcome.turns.len() <= 3);
    let _ = std::fs::remove_dir_all(&dir);
}
