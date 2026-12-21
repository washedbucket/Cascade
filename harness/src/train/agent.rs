//! Cascade Mini: a small agent model that trains on this computer and then runs a MiniAGI-style loop in the engine.
//!
//! The model is an ordinary Llama-layout GGUF with its own learned vocabulary, so every part of the engine opens it.
//! It learns one step format: a thought, one command and its argument; the loop runs the command through Cascade's own
//! tools (workspace-confined files, the command sandbox, the network policy) and feeds the result back as an
//! observation, keeping older steps as a short memory, until the model answers with `done`.

use super::{Blueprint, CreateJob, Progress, Schedule};
use crate::engine::chat::{self, Message};
use crate::engine::model::LoadedModel;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub const SYSTEM: &str = "You are Cascade Mini, a small autonomous agent. Work toward the objective one step at a time.
Answer every turn with exactly this format:
THOUGHT: what you think and plan
COMMAND: one command name
ARG: the argument
Commands: calculate (a math expression), read_file (a path), write_file (a path, a new line, then the content), list_files (a folder), run_command (a program and its arguments, no shell), web_search (search words), remember (a note to keep), done (the final answer).
After each command you get an OBSERVATION with its result. Finish with done.";

pub const COMMANDS: [&str; 8] =
    ["calculate", "read_file", "write_file", "list_files", "run_command", "web_search", "remember", "done"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    /// About 3M parameters: trains in minutes on a laptop processor.
    #[doc = " About 3M parameters: trains in minutes on a laptop processor."]
    #[default]
    Tiny,
    /// About 15M parameters.
    #[doc = " About 15M parameters."]
    Small,
    /// About 40M parameters.
    #[doc = " About 40M parameters."]
    Base,
}

pub fn blueprint(size: Size, name: &str) -> Blueprint {
    let (width, layers, heads, heads_kv, feed_forward, context) = match size {
        Size::Tiny => (192, 4, 4, 2, 512, 1024),
        Size::Small => (384, 6, 6, 2, 1024, 1024),
        Size::Base => (512, 8, 8, 4, 1408, 2048),
    };
    Blueprint {
        name: name.into(),
        width,
        layers,
        heads,
        heads_kv,
        feed_forward,
        context,
        rope_base: 10000.0,
        eps: 1e-5,
        tie_embeddings: true,
        ..Blueprint::default()
    }
}

pub fn schedule() -> Schedule {
    Schedule {
        learning_rate: 1e-3,
        weight_decay: 0.01,
        epochs: 2,
        max_len: 512,
        accumulate: 8,
        warmup: 50,
        seed: 42,
        save_every: 200,
        ..Schedule::default()
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }

    fn number(&mut self, low: i64, high: i64) -> i64 {
        low + (self.next() % (high - low + 1) as u64) as i64
    }
}

fn step(thought: &str, command: &str, arg: &str) -> String {
    format!("THOUGHT: {thought}\nCOMMAND: {command}\nARG: {arg}")
}

fn observation(text: &str) -> String {
    format!("OBSERVATION: {text}")
}

const NAMES: &[&str] = &[
    "notes", "todo", "plan", "report", "ideas", "summary", "draft", "list", "journal", "readme", "shopping", "tasks",
    "budget", "recipe", "log",
];
const EXTS: &[&str] = &["txt", "md"];
const FOLDERS: &[&str] = &["src", "docs", "data", "notes", "scripts", "assets", "tests", "config"];
const WORDS: &[&str] = &[
    "apple", "river", "garden", "engine", "window", "planet", "music", "forest", "bridge", "candle", "silver", "ocean",
    "winter", "orange", "pencil", "rocket",
];
const COLORS: &[&str] = &["blue", "green", "red", "purple", "yellow", "orange", "black", "white", "teal", "pink"];
const FACTS: &[(&str, &str, &str)] = &[
    ("the capital of France", "capital of France", "Paris"),
    ("the capital of Japan", "capital of Japan", "Tokyo"),
    ("the capital of Turkey", "capital of Turkey", "Ankara"),
    ("the capital of Canada", "capital of Canada", "Ottawa"),
    ("the capital of Brazil", "capital of Brazil", "Brasilia"),
    ("the largest planet", "largest planet in the solar system", "Jupiter"),
    ("the boiling point of water at sea level", "boiling point of water", "100 degrees Celsius"),
    ("who wrote Hamlet", "Hamlet author", "William Shakespeare"),
    ("the speed of light", "speed of light", "about 299,792 km per second"),
    ("the tallest mountain", "tallest mountain on Earth", "Mount Everest"),
    ("the chemical symbol for gold", "chemical symbol gold", "Au"),
    ("how many continents there are", "number of continents", "seven"),
];

fn file(rng: &mut Rng) -> String {
    format!("{}.{}", rng.pick(NAMES), rng.pick(EXTS))
}

fn sentence(rng: &mut Rng) -> String {
    let n = 3 + rng.below(4);
    let words: Vec<&str> = (0..n).map(|_| rng.pick(WORDS)).collect();
    let mut s = words.join(" ");
    if let Some(first) = s.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    s + "."
}

fn arithmetic(rng: &mut Rng) -> (String, String) {
    let (a, b) = (rng.number(2, 999), rng.number(2, 99));
    let (op, value) = match rng.below(4) {
        0 => ("+", (a + b).to_string()),
        1 => ("-", (a - b).to_string()),
        2 => ("*", (a * b).to_string()),
        _ => ("/", format_number(a as f64 / b as f64)),
    };
    (format!("{a} {op} {b}"), value)
}

fn format_number(v: f64) -> String {
    if v.fract().abs() < 1e-9 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// One training conversation: the system prompt, an objective, and the steps and observations that solve it.
fn episode(rng: &mut Rng) -> Vec<(String, String)> {
    let mut turns: Vec<(String, String)> = Vec::new();
    let user = |turns: &mut Vec<(String, String)>, t: String| turns.push(("user".into(), t));
    let agent = |turns: &mut Vec<(String, String)>, t: String| turns.push(("assistant".into(), t));
    match rng.below(11) {
        0 => {
            let (expr, value) = arithmetic(rng);
            let ask = [
                format!("What is {expr}?"),
                format!("Calculate {expr}."),
                format!("How much is {expr}?"),
                format!("Work out {expr} for me."),
            ];
            user(&mut turns, ask[rng.below(ask.len())].clone());
            agent(
                &mut turns,
                step("I need to compute this exactly, so I will use the calculator.", "calculate", &expr),
            );
            user(&mut turns, observation(&value));
            agent(&mut turns, step("The calculator gave the result.", "done", &format!("{expr} = {value}")));
        }
        1 => {
            let (a, b, c) = (rng.number(2, 90), rng.number(2, 90), rng.number(2, 12));
            let value = (a + b) * c;
            user(&mut turns, format!("Add {a} and {b}, then multiply the sum by {c}."));
            agent(
                &mut turns,
                step(
                    "I can do both operations in one expression with parentheses.",
                    "calculate",
                    &format!("({a} + {b}) * {c}"),
                ),
            );
            user(&mut turns, observation(&value.to_string()));
            agent(&mut turns, step("That is the final value.", "done", &format!("({a} + {b}) * {c} = {value}")));
        }
        2 => {
            let name = file(rng);
            let text = sentence(rng);
            user(&mut turns, format!("Create a file called {name} that says: {text}"));
            agent(
                &mut turns,
                step(&format!("I will write the text into {name}."), "write_file", &format!("{name}\n{text}")),
            );
            user(&mut turns, observation(&format!("wrote {} bytes to {name}", text.len())));
            agent(
                &mut turns,
                step("The file is written.", "done", &format!("I created {name} with the text you asked for.")),
            );
        }
        3 => {
            let name = file(rng);
            let text = sentence(rng);
            let ask = [
                format!("What does {name} say?"),
                format!("Read {name} and tell me what is in it."),
                format!("Show me the contents of {name}."),
            ];
            user(&mut turns, ask[rng.below(ask.len())].clone());
            agent(&mut turns, step(&format!("I need to read {name} first."), "read_file", &name));
            user(&mut turns, observation(&text));
            agent(&mut turns, step("I have the contents now.", "done", &format!("{name} says: {text}")));
        }
        4 => {
            let folder = rng.pick(FOLDERS);
            let files: Vec<String> = (0..2 + rng.below(3))
                .map(|_| file(rng))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            user(&mut turns, format!("Which files are in the {folder} folder?"));
            agent(&mut turns, step(&format!("I will list the {folder} folder."), "list_files", folder));
            user(&mut turns, observation(&files.join("\n")));
            agent(
                &mut turns,
                step("I can see the files.", "done", &format!("The {folder} folder has {}.", files.join(", "))),
            );
        }
        5 => {
            let name = file(rng);
            let lines = rng.number(3, 400);
            user(&mut turns, format!("How many lines are in {name}?"));
            agent(
                &mut turns,
                step("The wc program counts lines without needing a shell.", "run_command", &format!("wc -l {name}")),
            );
            user(&mut turns, observation(&format!("{lines} {name}")));
            agent(&mut turns, step("wc printed the count.", "done", &format!("{name} has {lines} lines.")));
        }
        6 => {
            let (question, query, answer) = FACTS[rng.below(FACTS.len())];
            user(&mut turns, format!("Find out {question}."));
            agent(&mut turns, step("I do not know this for certain, so I will search the web.", "web_search", query));
            user(
                &mut turns,
                observation(&format!("1. {answer} - encyclopedia: {query} is {answer}.\n2. Facts about the {query}")),
            );
            agent(&mut turns, step("The search results agree.", "done", &format!("The answer is {answer}.")));
        }
        7 => {
            let name = file(rng);
            let wrong = format!("{}.{}", rng.pick(NAMES), if name.ends_with("txt") { "md" } else { "txt" });
            let text = sentence(rng);
            user(&mut turns, format!("Read the {} file.", name.split('.').next().unwrap_or("notes")));
            agent(&mut turns, step("I will guess the file name and read it.", "read_file", &wrong));
            user(&mut turns, observation(&format!("error: {wrong} does not exist")));
            agent(
                &mut turns,
                step("That name was wrong. I will list the folder to find the right file.", "list_files", "."),
            );
            user(&mut turns, observation(&format!("{name}\nsrc/")));
            agent(&mut turns, step(&format!("The file is {name}."), "read_file", &name));
            user(&mut turns, observation(&text));
            agent(&mut turns, step("Now I have it.", "done", &format!("{name} says: {text}")));
        }
        8 => {
            let color = rng.pick(COLORS);
            user(&mut turns, format!("Remember that my favorite color is {color}."));
            agent(&mut turns, step("I should keep this as a note.", "remember", &format!("favorite color: {color}")));
            user(&mut turns, observation("noted"));
            agent(
                &mut turns,
                step("The note is saved.", "done", &format!("I will remember that your favorite color is {color}.")),
            );
        }
        9 => {
            let (expr, value) = arithmetic(rng);
            let name = file(rng);
            user(&mut turns, format!("Compute {expr} and save the answer in {name}."));
            agent(&mut turns, step("First I compute the value.", "calculate", &expr));
            user(&mut turns, observation(&value));
            agent(&mut turns, step(&format!("Now I write it into {name}."), "write_file", &format!("{name}\n{value}")));
            user(&mut turns, observation(&format!("wrote {} bytes to {name}", value.len())));
            agent(&mut turns, step("Both parts are finished.", "done", &format!("{expr} = {value}, saved in {name}.")));
        }
        _ => {
            let greet = ["Say hello.", "Hi! Who are you?", "Introduce yourself in one sentence."];
            user(&mut turns, greet[rng.below(greet.len())].to_string());
            agent(
                &mut turns,
                step(
                    "This needs no tools.",
                    "done",
                    "Hello! I am Cascade Mini, a small agent that works step by step with files, a calculator, commands and search.",
                ),
            );
        }
    }
    turns
}

/// Writes a training set of `episodes` agent conversations as JSONL in the chat format the trainer reads.
pub fn write_dataset(path: &Path, episodes: usize, seed: u64, extra: Option<&Path>) -> Result<usize> {
    let mut rng = Rng(seed.max(1));
    let mut out = String::new();
    for _ in 0..episodes {
        let mut messages = vec![json!({"role": "system", "content": SYSTEM})];
        for (role, content) in episode(&mut rng) {
            messages.push(json!({"role": role, "content": content}));
        }
        out.push_str(&json!({ "messages": messages }).to_string());
        out.push('\n');
    }
    let mut count = episodes;
    if let Some(extra) = extra {
        let text = std::fs::read_to_string(extra).with_context(|| format!("cannot read {}", extra.display()))?;
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            serde_json::from_str::<serde_json::Value>(line)
                .with_context(|| format!("{} has a line that is not JSON", extra.display()))?;
            out.push_str(line);
            out.push('\n');
            count += 1;
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, out)?;
    Ok(count)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentJob {
    pub output: PathBuf,
    #[serde(default)]
    pub size: Size,
    #[serde(default = "default_episodes")]
    pub episodes: usize,
    /// More conversations in the trainer's JSONL format, added to the generated ones.
    #[serde(default)]
    pub data: Option<PathBuf>,
    #[serde(default)]
    pub vocab: usize,
    #[serde(default = "schedule")]
    pub schedule: Schedule,
}

fn default_episodes() -> usize {
    2000
}

/// Trains Cascade Mini from nothing: generates the agent episodes, learns a vocabulary from them and trains the model.
pub fn train(job: &AgentJob, cancel: &AtomicBool, report: &mut dyn FnMut(Progress)) -> Result<PathBuf> {
    ensure!((1..=1_000_000).contains(&job.episodes), "episodes must be 1 to 1,000,000");
    let name = job
        .output
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("cascade-mini")
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect::<String>();
    let data = job.output.with_extension("dataset.jsonl");
    write_dataset(&data, job.episodes, job.schedule.seed, job.data.as_deref())?;
    let mut metadata = std::collections::BTreeMap::new();
    metadata.insert("cascade.agent.system".to_string(), SYSTEM.to_string());
    metadata.insert("cascade.agent.commands".to_string(), COMMANDS.join(","));
    let create = CreateJob {
        blueprint: blueprint(job.size, if name.is_empty() { "cascade-mini" } else { &name }),
        tokenizer: PathBuf::new(),
        data,
        output: job.output.clone(),
        vocab: if job.vocab == 0 { 2048 } else { job.vocab },
        metadata,
        schedule: job.schedule.clone(),
    };
    super::create(&create, cancel, report)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Action {
    pub thought: String,
    pub command: String,
    pub arg: String,
}

/// Reads one model reply; a reply without a COMMAND line is treated as a final answer.
pub fn parse(reply: &str) -> Action {
    let mut thought = String::new();
    let mut command = String::new();
    let mut arg = String::new();
    let mut in_arg = false;
    for line in reply.lines() {
        if in_arg {
            arg.push('\n');
            arg.push_str(line);
        } else if let Some(rest) = line.trim_start().strip_prefix("THOUGHT:") {
            thought = rest.trim().to_string();
        } else if let Some(rest) = line.trim_start().strip_prefix("COMMAND:") {
            command = rest.trim().to_ascii_lowercase();
        } else if let Some(rest) = line.trim_start().strip_prefix("ARG:") {
            arg = rest.trim_start().to_string();
            in_arg = true;
        }
    }
    if command.is_empty() {
        return Action { thought, command: "done".into(), arg: reply.trim().to_string() };
    }
    Action { thought, command, arg: arg.trim_end().to_string() }
}

pub trait Executor {
    /// Runs one command and returns what the agent observes; failures are observations too.
    fn run(&mut self, command: &str, arg: &str, notes: &mut Vec<String>) -> Result<String>;
}

#[derive(Debug, Clone)]
pub struct RunOptions {
    pub max_steps: usize,
    pub max_tokens: usize,
    pub context: usize,
    pub temperature: f32,
    pub seed: u64,
    pub keep_steps: usize,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self { max_steps: 12, max_tokens: 256, context: 2048, temperature: 0.2, seed: 0, keep_steps: 6 }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Turn {
    pub action: Action,
    pub observation: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub answer: Option<String>,
    pub turns: Vec<Turn>,
    pub notes: Vec<String>,
}

const OBSERVATION_LIMIT: usize = 1200;

fn clip(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let kept: String = text.chars().take(limit).collect();
    format!("{kept} ... ({} more characters)", text.chars().count() - limit)
}

fn transcript(
    model: &LoadedModel,
    system: &str,
    objective: &str,
    turns: &[Turn],
    notes: &[String],
    keep: usize,
) -> String {
    let template = model.chat_template.unwrap_or(chat::Template::Chatml);
    let mut system = system.to_string();
    if !notes.is_empty() {
        system.push_str("\nNOTES:\n");
        system.push_str(&notes.join("\n"));
    }
    let skipped = turns.len().saturating_sub(keep);
    let mut objective = objective.to_string();
    if skipped > 0 {
        // Older steps fold into a short memory so the context never fills, as MiniAGI summarizes its history.
        objective.push_str("\nMEMORY OF EARLIER STEPS:");
        for (i, t) in turns[..skipped].iter().enumerate() {
            objective.push_str(&format!(
                "\n{}. {} {} -> {}",
                i + 1,
                t.action.command,
                clip(&t.action.arg, 60),
                clip(&t.observation, 100)
            ));
        }
    }
    let mut owned: Vec<(String, String)> = vec![("system".into(), system), ("user".into(), objective)];
    for t in &turns[skipped..] {
        owned.push((
            "assistant".into(),
            format!("THOUGHT: {}\nCOMMAND: {}\nARG: {}", t.action.thought, t.action.command, t.action.arg),
        ));
        owned.push(("user".into(), observation(&t.observation)));
    }
    let messages: Vec<Message<'_>> =
        owned.iter().map(|(r, c)| Message { role: r.as_str(), content: c.as_str() }).collect();
    chat::apply(template, &messages, true)
}

/// The agent loop: ask the model for a step, run it, show the observation, repeat until `done` or the step limit.
pub fn run(
    model: &LoadedModel,
    objective: &str,
    options: &RunOptions,
    executor: &mut dyn Executor,
    on_turn: &mut dyn FnMut(&Turn),
) -> Result<Outcome> {
    ensure!(!objective.trim().is_empty(), "the objective is empty");
    let system = model.agent_system.clone().unwrap_or_else(|| SYSTEM.to_string());
    let mut turns: Vec<Turn> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let context = options.context.min(model.context_limit()).max(256);
    for index in 0..options.max_steps.max(1) {
        let mut keep = options.keep_steps.max(1);
        let mut prompt = transcript(model, &system, objective, &turns, &notes, keep);
        while keep > 1 && model.tokenizer.encode(&prompt, true).len() + options.max_tokens >= context {
            keep -= 1;
            prompt = transcript(model, &system, objective, &turns, &notes, keep);
        }
        let generate = crate::engine::local::GenerateOptions {
            max_tokens: options.max_tokens,
            context,
            sampling: crate::engine::sampler::SamplingParams {
                temperature: options.temperature,
                top_k: 40,
                top_p: 0.95,
                repeat_penalty: 1.05,
                repeat_window: 64,
                seed: options.seed.wrapping_add(index as u64),
                ..Default::default()
            },
            system: None,
            apply_template: false,
            draft: 0,
            helper: None,
            mtp: false,
        };
        let mut reply = String::new();
        crate::engine::local::generate(model, &prompt, &generate, |piece| reply.push_str(piece))?;
        let action = parse(&reply);
        if action.command == "done" {
            let turn = Turn { action: action.clone(), observation: String::new() };
            on_turn(&turn);
            turns.push(turn);
            return Ok(Outcome { answer: Some(action.arg), turns, notes });
        }
        let seen = if COMMANDS.contains(&action.command.as_str()) {
            match executor.run(&action.command, &action.arg, &mut notes) {
                Ok(text) => clip(&text, OBSERVATION_LIMIT),
                Err(error) => format!("error: {error:#}"),
            }
        } else {
            format!("error: {} is not a command; use one of {}", action.command, COMMANDS.join(", "))
        };
        let turn = Turn { action, observation: seen };
        on_turn(&turn);
        turns.push(turn);
    }
    Ok(Outcome { answer: None, turns, notes })
}

/// A safe calculator for `+ - * / % ^`, parentheses and decimals; the agent's replacement for running Python.
pub fn calculate(expression: &str) -> Result<f64> {
    struct P<'a> {
        s: &'a [u8],
        i: usize,
        depth: usize,
    }
    impl P<'_> {
        fn skip(&mut self) {
            while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
        }
        fn eat(&mut self, c: u8) -> bool {
            self.skip();
            if self.s.get(self.i) == Some(&c) {
                self.i += 1;
                true
            } else {
                false
            }
        }
        fn sum(&mut self) -> Result<f64> {
            let mut v = self.product()?;
            loop {
                if self.eat(b'+') {
                    v += self.product()?;
                } else if self.eat(b'-') {
                    v -= self.product()?;
                } else {
                    return Ok(v);
                }
            }
        }
        fn product(&mut self) -> Result<f64> {
            let mut v = self.power()?;
            loop {
                if self.eat(b'*') {
                    v *= self.power()?;
                } else if self.eat(b'/') {
                    let d = self.power()?;
                    ensure!(d != 0.0, "division by zero");
                    v /= d;
                } else if self.eat(b'%') {
                    let d = self.power()?;
                    ensure!(d != 0.0, "division by zero");
                    v %= d;
                } else {
                    return Ok(v);
                }
            }
        }
        fn power(&mut self) -> Result<f64> {
            let base = self.unary()?;
            if self.eat(b'^') {
                let exp = self.power()?;
                return Ok(base.powf(exp));
            }
            Ok(base)
        }
        fn unary(&mut self) -> Result<f64> {
            if self.eat(b'-') {
                return Ok(-self.unary()?);
            }
            if self.eat(b'+') {
                return self.unary();
            }
            if self.eat(b'(') {
                self.depth += 1;
                ensure!(self.depth < 64, "the expression is nested too deeply");
                let v = self.sum()?;
                ensure!(self.eat(b')'), "a parenthesis is not closed");
                self.depth -= 1;
                return Ok(v);
            }
            self.skip();
            let start = self.i;
            while self.i < self.s.len()
                && (self.s[self.i].is_ascii_digit()
                    || self.s[self.i] == b'.'
                    || self.s[self.i] == b'_'
                    || self.s[self.i] == b',')
            {
                self.i += 1;
            }
            let text: String =
                std::str::from_utf8(&self.s[start..self.i])?.chars().filter(|c| *c != '_' && *c != ',').collect();
            text.parse::<f64>().map_err(|_| anyhow::anyhow!("expected a number at position {}", start + 1))
        }
    }
    ensure!(expression.len() <= 1000, "the expression is too long");
    let mut p = P { s: expression.as_bytes(), i: 0, depth: 0 };
    let v = p.sum()?;
    p.skip();
    ensure!(p.i == p.s.len(), "unexpected text at position {}", p.i + 1);
    ensure!(v.is_finite(), "the result is not a finite number");
    Ok(v)
}

/// What the agent may touch beyond reading the workspace and calculating.
#[derive(Debug, Clone, Copy, Default)]
pub struct Allow {
    pub write: bool,
    pub run: bool,
    pub web: bool,
}

/// Runs commands with Cascade's tools, inside the workspace, asking `confirm` before anything that changes or reaches out.
pub struct Tools<'c> {
    pub workspace: PathBuf,
    pub allow: Allow,
    pub confirm: &'c mut dyn FnMut(&str, &str) -> bool,
    pub runtime: tokio::runtime::Handle,
}

fn split_args(line: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => current.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    out.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            (None, c) => {
                current.push(c);
                started = true;
            }
        }
    }
    ensure!(quote.is_none(), "a quote is not closed");
    if started {
        out.push(current);
    }
    Ok(out)
}

impl Executor for Tools<'_> {
    fn run(&mut self, command: &str, arg: &str, notes: &mut Vec<String>) -> Result<String> {
        let root = &self.workspace;
        match command {
            "calculate" => Ok(format_number(calculate(arg)?)),
            "remember" => {
                ensure!(notes.len() < 32, "the notes are full");
                notes.push(clip(arg.trim(), 300));
                Ok("noted".into())
            }
            "read_file" => {
                let path = crate::tools::workspace_path(root, arg.trim())?;
                ensure!(path.is_file(), "{} does not exist", arg.trim());
                let bytes = std::fs::read(&path)?;
                Ok(clip(&String::from_utf8_lossy(&bytes[..bytes.len().min(64 * 1024)]), OBSERVATION_LIMIT))
            }
            "list_files" => {
                let folder = if arg.trim().is_empty() { "." } else { arg.trim() };
                let path = crate::tools::workspace_path(root, folder)?;
                ensure!(path.is_dir(), "{folder} is not a folder");
                let mut names: Vec<String> = std::fs::read_dir(&path)?
                    .filter_map(|e| e.ok())
                    .map(|e| {
                        let name = e.file_name().to_string_lossy().into_owned();
                        if e.path().is_dir() { format!("{name}/") } else { name }
                    })
                    .filter(|n| !n.starts_with(".cascade"))
                    .collect();
                names.sort();
                names.truncate(200);
                Ok(if names.is_empty() { "(empty)".into() } else { names.join("\n") })
            }
            "write_file" => {
                ensure!(self.allow.write, "writing files is not allowed in this run (start it with --allow-write)");
                let (name, content) =
                    arg.split_once('\n').context("write_file needs a path, a new line, then the content")?;
                let path = crate::tools::writable_path(root, name.trim())?;
                ensure!((self.confirm)(command, arg), "the user declined");
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&path, content)?;
                Ok(format!("wrote {} bytes to {}", content.len(), name.trim()))
            }
            "run_command" => {
                ensure!(self.allow.run, "running programs is not allowed in this run (start it with --allow-run)");
                let argv = split_args(arg)?;
                crate::security::validate_argv(&argv)?;
                ensure!((self.confirm)(command, arg), "the user declined");
                let policy =
                    crate::tools::ToolPolicy { read: true, write: self.allow.write, execute: true, network: false };
                let (code, out, err) = self.runtime.block_on(crate::tools::execute(root, &policy, &argv))?;
                Ok(format!(
                    "{}{}{}",
                    out,
                    if err.is_empty() { String::new() } else { format!("\nstderr: {err}") },
                    if code == 0 { String::new() } else { format!("\nexit code {code}") }
                ))
            }
            "web_search" => {
                ensure!(self.allow.web, "web search is not allowed in this run (start it with --allow-web)");
                let policy = crate::network::load(root)?;
                ensure!((self.confirm)(command, arg), "the user declined");
                let report = self.runtime.block_on(crate::network::search::search(&policy, arg.trim(), 2, 5))?;
                let lines: Vec<String> = report
                    .results
                    .iter()
                    .enumerate()
                    .map(|(i, h)| format!("{}. {} - {} ({})", i + 1, h.title, h.snippet, h.url))
                    .collect();
                Ok(if lines.is_empty() { "no results".into() } else { lines.join("\n") })
            }
            other => bail!("{other} is not a command"),
        }
    }
}

#[derive(clap::Subcommand, Debug)]
pub enum TrainCommand {
    /// Train Cascade Mini, the built-in agent model, from generated agent episodes (and your own, with --data).
    #[doc = " Train Cascade Mini, the built-in agent model, from generated agent episodes (and your own, with --data)."]
    Agent {
        #[arg(long)]
        output: PathBuf,
        #[arg(long, value_enum, default_value = "tiny")]
        size: Size,
        #[arg(long, default_value_t = default_episodes())]
        episodes: usize,
        /// Extra conversations in JSONL (messages, prompt/completion or text lines).
        #[doc = " Extra conversations in JSONL (messages, prompt/completion or text lines)."]
        #[arg(long)]
        data: Option<PathBuf>,
        #[arg(long, default_value_t = 2048)]
        vocab: usize,
        #[arg(long, default_value_t = 2)]
        epochs: usize,
        #[arg(long, default_value_t = 1e-3)]
        learning_rate: f32,
        #[arg(long, default_value_t = 512)]
        max_len: usize,
        /// Only write the generated dataset next to the output and stop.
        #[doc = " Only write the generated dataset next to the output and stop."]
        #[arg(long)]
        dataset_only: bool,
    },
    /// Train a model from a JSON job file (blueprint, tokenizer, data, output); leave the tokenizer empty to learn one.
    #[doc = " Train a model from a JSON job file (blueprint, tokenizer, data, output); leave the tokenizer empty to learn one."]
    Create { job: PathBuf },
    /// Train a language model from one of the shapes (dense, moe, mla, mla-moe, hybrid, mtp) on a text dataset.
    #[doc = " Train a language model from one of the shapes (dense, moe, mla, mla-moe, hybrid, mtp) on a text dataset."]
    Preset {
        /// dense, moe, mla, mla-moe, hybrid or mtp.
        #[doc = " dense, moe, mla, mla-moe, hybrid or mtp."]
        preset: String,
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        output: PathBuf,
        /// A GGUF model, Hugging Face folder or tokenizer.json to take the vocabulary from; none learns one.
        #[doc = " A GGUF model, Hugging Face folder or tokenizer.json to take the vocabulary from; none learns one."]
        #[arg(long)]
        tokenizer: Option<PathBuf>,
        #[arg(long, default_value_t = 1)]
        epochs: usize,
        #[arg(long, default_value_t = 1e-3)]
        learning_rate: f32,
    },
    /// Train a base beyond text: classifier, vision, audio, omni, image, video or shape (see `train bases`).
    #[doc = " Train a base beyond text: classifier, vision, audio, omni, image, video or shape (see `train bases`)."]
    Base {
        /// classifier, vision, audio, omni, image, video or shape.
        #[doc = " classifier, vision, audio, omni, image, video or shape."]
        kind: String,
        /// A JSONL file, or for image, video and shape a folder of files.
        #[doc = " A JSONL file, or for image, video and shape a folder of files."]
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        output: PathBuf,
        /// A JSON file with the base's shape (see `train::bases::Spec`); none uses the kind's defaults.
        #[doc = " A JSON file with the base's shape (see `train::bases::Spec`); none uses the kind's defaults."]
        #[arg(long)]
        spec: Option<PathBuf>,
        #[arg(long, default_value_t = 4)]
        epochs: usize,
        #[arg(long, default_value_t = 1e-3)]
        learning_rate: f32,
    },
    /// List the language model presets and the other bases training can start from.
    #[doc = " List the language model presets and the other bases training can start from."]
    Bases,
    /// Run a model trained from a base: classify, answer about a picture or sound, or generate a picture, video or shape.
    #[doc = " Run a model trained from a base: classify, answer about a picture or sound, or generate a picture, video or shape."]
    Run {
        model: PathBuf,
        /// The text, question or prompt.
        #[doc = " The text, question or prompt."]
        #[arg(default_value = "")]
        prompt: String,
        #[arg(long)]
        image: Option<PathBuf>,
        #[arg(long)]
        audio: Option<PathBuf>,
        /// Where a generated file goes (.png, .gif, .mp4 or .glb).
        #[doc = " Where a generated file goes (.png, .gif, .mp4 or .glb)."]
        #[arg(long)]
        output: Option<PathBuf>,
        #[arg(long, default_value_t = 32)]
        steps: usize,
        #[arg(long, default_value_t = 2.0)]
        guidance: f32,
    },
    /// Fine-tune a ready model (GGUF or Hugging Face folder) with a LoRA adapter; small and fast.
    #[doc = " Fine-tune a ready model (GGUF or Hugging Face folder) with a LoRA adapter; small and fast."]
    Lora {
        model: PathBuf,
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value_t = 8)]
        rank: usize,
        #[arg(long, default_value_t = 1)]
        epochs: usize,
        #[arg(long, default_value_t = 2e-4)]
        learning_rate: f32,
    },
    /// Post-train every chosen projection of a ready model at full precision and write a complete model.
    #[doc = " Post-train every chosen projection of a ready model at full precision and write a complete model."]
    Finetune {
        model: PathBuf,
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        output: PathBuf,
        /// Projections to train, such as attn_q or ffn_down; none trains all of them.
        #[doc = " Projections to train, such as attn_q or ffn_down; none trains all of them."]
        #[arg(long = "target")]
        targets: Vec<String>,
        #[arg(long, default_value = "f16")]
        store: String,
        #[arg(long, default_value_t = 1)]
        epochs: usize,
        #[arg(long, default_value_t = 2e-5)]
        learning_rate: f32,
    },
    /// Distill a teacher (an API model `provider:<id>:<model>` or a local `local:<id>`) into a student
    /// GGUF model: the teacher answers prompts (and writes prompts about --topics when needed), and
    /// a local teacher with the same tokenizer also passes its token distributions.
    #[doc = " Distill a teacher (an API model `provider:<id>:<model>` or a local `local:<id>`) into a student"]
    #[doc = " GGUF model: the teacher answers prompts (and writes prompts about --topics when needed), and"]
    #[doc = " a local teacher with the same tokenizer also passes its token distributions."]
    Distill {
        #[arg(long)]
        teacher: String,
        #[arg(long)]
        student: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        prompts: Option<PathBuf>,
        #[arg(long, default_value = "")]
        topics: String,
        #[arg(long, default_value_t = 200)]
        count: usize,
        /// lora or full
        #[doc = " lora or full"]
        #[arg(long, default_value = "lora")]
        method: String,
        #[arg(long, default_value_t = 16)]
        rank: usize,
        #[arg(long, default_value_t = 2)]
        epochs: usize,
        /// Train on the teacher's text only, even when its distributions are available.
        #[doc = " Train on the teacher's text only, even when its distributions are available."]
        #[arg(long)]
        text_only: bool,
    },
    /// Fold a LoRA adapter into its base model.
    #[doc = " Fold a LoRA adapter into its base model."]
    Merge {
        base: PathBuf,
        adapter: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value_t = 1.0)]
        strength: f32,
    },
    /// Export a model: `gguf-f16`, `gguf-q8_0`, `gguf-q4_0` (one GGUF file) or `hf-f16`, `hf-bf16`, `hf-f32`
    /// (a Hugging Face folder with safetensors, config.json and tokenizer.json).
    #[doc = " Export a model: `gguf-f16`, `gguf-q8_0`, `gguf-q4_0` (one GGUF file) or `hf-f16`, `hf-bf16`, `hf-f32`"]
    #[doc = " (a Hugging Face folder with safetensors, config.json and tokenizer.json)."]
    Export {
        model: PathBuf,
        output: PathBuf,
        #[arg(long, default_value = "gguf-q8_0")]
        format: String,
    },
}

#[derive(clap::Subcommand, Debug)]
pub enum AgentCommand {
    /// Run an agent model on an objective, MiniAGI style: think, run one command, observe, repeat.
    #[doc = " Run an agent model on an objective, MiniAGI style: think, run one command, observe, repeat."]
    Run {
        model: PathBuf,
        objective: String,
        #[arg(long, default_value_t = 12)]
        steps: usize,
        #[arg(long, default_value_t = 2048)]
        context: usize,
        #[arg(long, default_value_t = 0.2)]
        temperature: f32,
        /// Let the agent create and change files in the workspace.
        #[doc = " Let the agent create and change files in the workspace."]
        #[arg(long)]
        allow_write: bool,
        /// Let the agent run programs in Cascade's sandbox (no shells or interpreters).
        #[doc = " Let the agent run programs in Cascade's sandbox (no shells or interpreters)."]
        #[arg(long)]
        allow_run: bool,
        /// Let the agent search the web under the workspace network policy.
        #[doc = " Let the agent search the web under the workspace network policy."]
        #[arg(long)]
        allow_web: bool,
        /// Do not ask before each write, program or search.
        #[doc = " Do not ask before each write, program or search."]
        #[arg(long)]
        yes: bool,
    },
}

/// Writes a model in another format (see `TrainCommand::Export`).
pub fn export(model: &Path, output: &Path, format: &str) -> Result<PathBuf> {
    use crate::engine::hf;
    match format {
        "gguf-f16" => hf::convert(model, output, hf::Store::F16),
        "gguf-q8_0" => hf::convert(model, output, hf::Store::Q8_0),
        "gguf-q4_0" => hf::convert(model, output, hf::Store::Q4_0),
        "hf-f16" => hf::export_hf(model, output, "F16"),
        "hf-bf16" => hf::export_hf(model, output, "BF16"),
        "hf-f32" => hf::export_hf(model, output, "F32"),
        other => {
            bail!("{other} is not an export format; use gguf-f16, gguf-q8_0, gguf-q4_0, hf-f16, hf-bf16 or hf-f32")
        }
    }
}

fn print_progress(p: Progress) {
    eprintln!(
        "epoch {} step {}/{} loss {:.4} {:.0} tokens/s {}",
        p.epoch + 1,
        p.step,
        p.total,
        p.loss,
        p.tokens_per_second,
        p.note
    );
}

pub async fn handle_train(command: TrainCommand) -> Result<()> {
    let output = tokio::task::spawn_blocking(move || -> Result<PathBuf> {
        let cancel = AtomicBool::new(false);
        match command {
            TrainCommand::Agent {
                output,
                size,
                episodes,
                data,
                vocab,
                epochs,
                learning_rate,
                max_len,
                dataset_only,
            } => {
                if dataset_only {
                    let path = output.with_extension("dataset.jsonl");
                    let count = write_dataset(&path, episodes, schedule().seed, data.as_deref())?;
                    eprintln!("{count} conversations");
                    return Ok(path);
                }
                let job = AgentJob {
                    output,
                    size,
                    episodes,
                    data,
                    vocab,
                    schedule: Schedule { epochs, learning_rate, max_len, ..schedule() },
                };
                train(&job, &cancel, &mut print_progress)
            }
            TrainCommand::Distill {
                teacher,
                student,
                output,
                prompts,
                topics,
                count,
                method,
                rank,
                epochs,
                text_only,
            } => {
                let workspace = crate::config::canonical_workspace(
                    &std::env::var_os("CASCADE_WORKSPACE").map(PathBuf::from).unwrap_or_else(crate::config::root),
                )?;
                let job = super::distill::DistillJob {
                    teacher,
                    student,
                    output,
                    prompts,
                    topics,
                    count,
                    method,
                    rank,
                    logits: !text_only,
                    schedule: Schedule { epochs, ..super::distill::DistillJob::default().schedule },
                    ..Default::default()
                };
                super::distill::distill(&workspace, &job, &cancel, &mut print_progress)
            }
            TrainCommand::Preset { preset, data, output, tokenizer, epochs, learning_rate } => {
                let blueprint = super::Blueprint::preset(&preset)?;
                let job = CreateJob {
                    blueprint,
                    tokenizer: tokenizer.unwrap_or_default(),
                    data,
                    output,
                    vocab: 0,
                    metadata: Default::default(),
                    schedule: Schedule { epochs, learning_rate, ..Schedule::default() },
                };
                super::create(&job, &cancel, &mut print_progress)
            }
            TrainCommand::Base { kind, data, output, spec, epochs, learning_rate } => {
                let kind = super::bases::KINDS
                    .iter()
                    .find(|(_, name, _)| *name == kind)
                    .map(|(k, _, _)| *k)
                    .with_context(|| format!("unknown base {kind}; run `cascade train bases`"))?;
                let spec = match spec {
                    Some(path) => serde_json::from_slice(
                        &std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?,
                    )?,
                    None => super::bases::Spec::for_kind(kind),
                };
                let spec = super::bases::Spec { kind, ..spec };
                let job = super::bases::Job {
                    spec,
                    data,
                    output,
                    tokenizer: PathBuf::new(),
                    schedule: Schedule { epochs, learning_rate, ..Schedule::default() },
                };
                super::bases::train(&job, &cancel, &mut print_progress)
            }
            TrainCommand::Bases => {
                println!("Language models (`cascade train preset <name>`):");
                for (name, about) in super::PRESETS {
                    println!("  {name:<10} {about}");
                }
                println!("Other bases (`cascade train base <name>`):");
                for (_, name, about) in super::bases::KINDS {
                    println!("  {name:<10} {about}");
                }
                Ok(PathBuf::new())
            }
            TrainCommand::Run { model, prompt, image, audio, output, steps, guidance } => {
                let answer = super::bases::run(
                    &model,
                    &super::bases::Request {
                        prompt,
                        image,
                        audio,
                        output,
                        steps,
                        guidance,
                        max_tokens: 128,
                        ..Default::default()
                    },
                )?;
                if let Some(text) = &answer.text {
                    println!("{text}");
                }
                for (label, p) in answer.labels.iter().take(5) {
                    println!("  {label}: {:.1}%", p * 100.0);
                }
                Ok(answer.file.unwrap_or_default())
            }
            TrainCommand::Create { job } => {
                let job: CreateJob = serde_json::from_slice(
                    &std::fs::read(&job).with_context(|| format!("cannot read {}", job.display()))?,
                )?;
                super::create(&job, &cancel, &mut print_progress)
            }
            TrainCommand::Lora { model, data, output, rank, epochs, learning_rate } => {
                let job = super::LoraJob {
                    model,
                    data,
                    output,
                    rank,
                    alpha: 2.0 * rank as f32,
                    targets: super::LoraJob::default_targets(),
                    schedule: Schedule { epochs, learning_rate, ..Schedule::default() },
                    method: Default::default(),
                };
                super::lora(&job, &cancel, &mut print_progress)
            }
            TrainCommand::Finetune { model, data, output, targets, store, epochs, learning_rate } => {
                let job = super::FinetuneJob {
                    model,
                    data,
                    output,
                    targets,
                    store,
                    schedule: Schedule { epochs, learning_rate, ..Schedule::default() },
                };
                super::finetune(&job, &cancel, &mut print_progress)
            }
            TrainCommand::Merge { base, adapter, output, strength } => super::merge(&base, &adapter, &output, strength),
            TrainCommand::Export { model, output, format } => export(&model, &output, &format),
        }
    })
    .await??;
    if !output.as_os_str().is_empty() {
        println!("{}", output.display());
    }
    Ok(())
}

pub async fn handle_agent(workspace: &Path, command: AgentCommand) -> Result<()> {
    let AgentCommand::Run { model, objective, steps, context, temperature, allow_write, allow_run, allow_web, yes } =
        command;
    let workspace = workspace.to_path_buf();
    let runtime = tokio::runtime::Handle::current();
    let outcome = tokio::task::spawn_blocking(move || -> Result<Outcome> {
        let loaded = LoadedModel::open(&model)?;
        let mut confirm = |command: &str, arg: &str| -> bool {
            if yes {
                return true;
            }
            eprint!("\nThe agent wants to {command}:\n{arg}\nAllow? [y/N] ");
            let mut answer = String::new();
            std::io::stdin().read_line(&mut answer).is_ok() && matches!(answer.trim(), "y" | "Y" | "yes")
        };
        let mut tools = Tools {
            workspace,
            allow: Allow { write: allow_write, run: allow_run, web: allow_web },
            confirm: &mut confirm,
            runtime,
        };
        let options = RunOptions { max_steps: steps, context, temperature, ..RunOptions::default() };
        run(&loaded, &objective, &options, &mut tools, &mut |turn| {
            eprintln!(
                "\nTHOUGHT: {}\nCOMMAND: {} {}",
                turn.action.thought,
                turn.action.command,
                clip(&turn.action.arg, 200)
            );
            if !turn.observation.is_empty() {
                eprintln!("OBSERVATION: {}", clip(&turn.observation, 400));
            }
        })
    })
    .await??;
    match outcome.answer {
        Some(answer) => println!("{answer}"),
        None => println!("The agent used all {} steps without finishing.", outcome.turns.len()),
    }
    Ok(())
}
