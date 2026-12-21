//! Routines: scheduled and event-triggered steps the assistant runs on its own, validated, sealed, bounded in rate and
//! never run in bypass mode.

pub mod runtime;

use crate::config::PermissionMode;
use anyhow::{Context as _, Result, ensure};
use chrono::{DateTime, Datelike, Local, NaiveTime, TimeZone, Utc, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PURPOSE: &str = "routines";
pub const MAX_ROUTINES: usize = 256;
pub const MAX_STEPS: usize = 32;
pub const MIN_EVERY_MINUTES: u32 = 1;
pub const MAX_RUNS_PER_HOUR: usize = 120;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Trigger {
    At {
        time: String,
        #[serde(default)]
        days: Vec<Weekday>,
    },
    Every {
        minutes: u32,
    },
    Once {
        at: DateTime<Utc>,
    },
    Event {
        source: String,
        #[serde(default)]
        filter: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Step {
    Connector {
        connector: String,
        ability: String,
        #[serde(default)]
        input: Value,
    },
    Flow {
        name: String,
        #[serde(default)]
        input: Option<String>,
    },
    Prompt {
        text: String,
        #[serde(default)]
        model: Option<String>,
    },
    Notify {
        title: String,
        #[serde(default)]
        body: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Routine {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub enabled: bool,
    pub trigger: Trigger,
    pub steps: Vec<Step>,
    #[serde(default = "manual")]
    pub mode: PermissionMode,
    #[serde(default)]
    pub chat: Option<String>,
    pub created: DateTime<Utc>,
    #[serde(default)]
    pub last_run: Option<DateTime<Utc>>,
}

fn manual() -> PermissionMode {
    PermissionMode::Manual
}

pub const EVENT_SOURCES: &[&str] = &[
    "app.start",
    "app.idle",
    "file.changed",
    "file.created",
    "browser.page",
    "browser.download",
    "chat.message",
    "connector",
    "webhook",
    "clipboard",
    "network.online",
];

fn valid_source(source: &str) -> bool {
    let root = source.split(':').next().unwrap_or("");
    EVENT_SOURCES.contains(&root)
        && source.len() <= 128
        && source.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b':' | b'_' | b'-'))
}

pub fn parse_time(text: &str) -> Result<NaiveTime> {
    NaiveTime::parse_from_str(text.trim(), "%H:%M").with_context(|| format!("{text} is not a time like 07:30"))
}

impl Trigger {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::At { time, days } => {
                parse_time(time)?;
                ensure!(days.len() <= 7, "too many days");
            }
            Self::Every { minutes } => {
                ensure!(*minutes >= MIN_EVERY_MINUTES && *minutes <= 60 * 24 * 31, "repeat every 1 minute to 31 days")
            }
            Self::Once { .. } => {}
            Self::Event { source, filter } => {
                ensure!(valid_source(source), "unknown event source {source}; use one of {}", EVENT_SOURCES.join(", "));
                ensure!(
                    filter.as_ref().is_none_or(|f| f.len() <= 256 && !f.chars().any(|c| c.is_control())),
                    "the event filter is invalid"
                );
            }
        }
        Ok(())
    }

    pub fn next_after(&self, after: DateTime<Utc>, last: Option<DateTime<Utc>>) -> Option<DateTime<Utc>> {
        match self {
            Self::Every { minutes } => {
                let step = chrono::Duration::minutes(*minutes as i64);
                Some(match last {
                    Some(last) if last + step > after => last + step,
                    _ => after,
                })
            }
            Self::Once { at } => (last.is_none()).then_some(*at),
            Self::At { time, days } => {
                let time = parse_time(time).ok()?;
                let local_after = after.with_timezone(&Local);
                for offset in 0..8 {
                    let date = local_after.date_naive() + chrono::Duration::days(offset);
                    if !days.is_empty() && !days.contains(&date.weekday()) {
                        continue;
                    }
                    let Some(candidate) = Local.from_local_datetime(&date.and_time(time)).earliest() else { continue };
                    let candidate = candidate.with_timezone(&Utc);
                    if candidate > after && last.is_none_or(|l| candidate > l) {
                        return Some(candidate);
                    }
                }
                None
            }
            Self::Event { .. } => None,
        }
    }

    pub fn matches(&self, event: &Event) -> bool {
        let Self::Event { source, filter } = self else { return false };
        let exact = source == &event.source;
        let prefix = event.source.starts_with(&format!("{source}:"));
        if !(exact || prefix) {
            return false;
        }
        match filter {
            None => true,
            Some(filter) => glob(filter, &event.subject),
        }
    }
}

pub fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti, mut star, mut mark) = (0usize, 0usize, None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub source: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub data: Value,
    pub at: DateTime<Utc>,
}

impl Event {
    pub fn new(source: &str, subject: &str, data: Value) -> Self {
        Self { source: source.into(), subject: subject.chars().take(1000).collect(), data, at: Utc::now() }
    }
}

impl Step {
    pub fn validate(&self, workspace: &Path) -> Result<()> {
        match self {
            Self::Connector { connector, ability, input } => {
                let manifest = crate::connectors::find(workspace, connector)?.manifest();
                ensure!(manifest.ability(ability).is_some(), "{connector} has no ability named {ability}");
                ensure!(input.is_object() || input.is_null(), "connector input must be a JSON object");
            }
            Self::Flow { name, .. } => {
                crate::flow::load(workspace, name)?;
            }
            Self::Prompt { text, model } => {
                ensure!(
                    !text.trim().is_empty() && text.len() <= 16 * 1024,
                    "a prompt step needs 1 to 16384 bytes of text"
                );
                if let Some(model) = model {
                    crate::model::adapter::capabilities_of(workspace, model)?;
                }
            }
            Self::Notify { title, body } => ensure!(
                !title.trim().is_empty() && title.len() <= 200 && body.len() <= 4000,
                "a notification needs a short title"
            ),
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Store {
    routines: Vec<Routine>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn directory(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("routines")
}

fn load_store(workspace: &Path) -> Result<Store> {
    let path = directory(workspace).join("routines.sealed");
    if !path.exists() {
        return Ok(Store::default());
    }
    let key = crate::vault::master_key(workspace)?;
    let plain = crate::vault::open(&key, PURPOSE, "store", &crate::vault::read_bounded(&path, 16 * 1024 * 1024)?)?;
    Ok(serde_json::from_slice(&plain)?)
}

fn save_store(workspace: &Path, store: &Store) -> Result<()> {
    let key = crate::vault::master_key(workspace)?;
    std::fs::create_dir_all(directory(workspace))?;
    crate::config::write_atomic(
        &directory(workspace).join("routines.sealed"),
        &crate::vault::seal(&key, PURPOSE, "store", &serde_json::to_vec(store)?)?,
    )
}

pub fn list(workspace: &Path) -> Result<Vec<Routine>> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    Ok(load_store(workspace)?.routines)
}

pub fn get(workspace: &Path, id: &str) -> Result<Routine> {
    list(workspace)?.into_iter().find(|r| r.id == id).with_context(|| format!("no routine with id {id}"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Draft {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub trigger: Trigger,
    pub steps: Vec<Step>,
    #[serde(default = "manual")]
    pub mode: PermissionMode,
}

pub fn validate(workspace: &Path, draft: &Draft) -> Result<()> {
    ensure!(
        !draft.name.trim().is_empty() && draft.name.chars().count() <= 100,
        "a routine needs a name of up to 100 characters"
    );
    ensure!(draft.description.len() <= 2000, "the description is too long");
    ensure!(!draft.steps.is_empty() && draft.steps.len() <= MAX_STEPS, "a routine needs 1 to {MAX_STEPS} steps");
    ensure!(
        draft.mode != PermissionMode::Bypass,
        "routines cannot run in bypass mode; risky steps always wait for approval"
    );
    draft.trigger.validate()?;
    for (index, step) in draft.steps.iter().enumerate() {
        step.validate(workspace).with_context(|| format!("step {}", index + 1))?;
    }
    Ok(())
}

pub fn create(workspace: &Path, draft: Draft, chat: Option<String>, enabled: bool) -> Result<Routine> {
    validate(workspace, &draft)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load_store(workspace)?;
    ensure!(store.routines.len() < MAX_ROUTINES, "at most {MAX_ROUTINES} routines can exist");
    let id: String = crate::vault::random_bytes::<8>()?.iter().map(|b| format!("{b:02x}")).collect();
    let routine = Routine {
        id,
        name: draft.name.trim().into(),
        description: draft.description,
        enabled,
        trigger: draft.trigger,
        steps: draft.steps,
        mode: draft.mode,
        chat,
        created: Utc::now(),
        last_run: None,
    };
    store.routines.push(routine.clone());
    save_store(workspace, &store)?;
    Ok(routine)
}

pub fn update(workspace: &Path, id: &str, change: impl FnOnce(&mut Routine) -> Result<()>) -> Result<Routine> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load_store(workspace)?;
    let routine = store.routines.iter_mut().find(|r| r.id == id).with_context(|| format!("no routine with id {id}"))?;
    change(routine)?;
    let draft = Draft {
        name: routine.name.clone(),
        description: routine.description.clone(),
        trigger: routine.trigger.clone(),
        steps: routine.steps.clone(),
        mode: routine.mode,
    };
    ensure!(draft.mode != PermissionMode::Bypass, "routines cannot run in bypass mode");
    draft.trigger.validate()?;
    let out = routine.clone();
    save_store(workspace, &store)?;
    Ok(out)
}

pub fn set_enabled(workspace: &Path, id: &str, enabled: bool) -> Result<Routine> {
    update(workspace, id, |r| {
        r.enabled = enabled;
        Ok(())
    })
}

pub fn delete(workspace: &Path, id: &str) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load_store(workspace)?;
    let before = store.routines.len();
    store.routines.retain(|r| r.id != id);
    ensure!(store.routines.len() < before, "no routine with id {id}");
    save_store(workspace, &store)
}

pub(crate) fn mark_ran(workspace: &Path, id: &str, at: DateTime<Utc>) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load_store(workspace)?;
    if let Some(routine) = store.routines.iter_mut().find(|r| r.id == id) {
        routine.last_run = Some(at);
        if matches!(routine.trigger, Trigger::Once { .. }) {
            routine.enabled = false;
        }
        save_store(workspace, &store)?;
    }
    Ok(())
}

pub fn next_due(routines: &[Routine], now: DateTime<Utc>) -> Option<(DateTime<Utc>, Vec<String>)> {
    let mut best: Option<(DateTime<Utc>, Vec<String>)> = None;
    for routine in routines.iter().filter(|r| r.enabled) {
        let Some(at) = routine.trigger.next_after(now - chrono::Duration::seconds(1), routine.last_run) else {
            continue;
        };
        match &mut best {
            Some((when, ids)) if at == *when => ids.push(routine.id.clone()),
            Some((when, _)) if at > *when => {}
            _ => best = Some((at, vec![routine.id.clone()])),
        }
    }
    best
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepResult {
    pub step: usize,
    pub ok: bool,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Run {
    pub routine: String,
    pub name: String,
    pub started: DateTime<Utc>,
    pub seconds: f64,
    pub cause: String,
    pub ok: bool,
    pub steps: Vec<StepResult>,
}

fn runs_log(workspace: &Path) -> crate::vault::log::Log<'_> {
    crate::vault::log::Log {
        workspace,
        path: directory(workspace).join("runs.log"),
        purpose: "routine-runs",
        id: "runs",
        max_record: 1024 * 1024,
        max_file: 64 * 1024 * 1024,
    }
}

pub fn runs(workspace: &Path, routine: Option<&str>, limit: usize) -> Result<Vec<Run>> {
    let mut all: Vec<Run> = runs_log(workspace).read(|r: &Run| routine.is_none_or(|id| r.routine == id), usize::MAX)?;
    let skip = all.len().saturating_sub(limit);
    Ok(all.split_off(skip))
}

pub fn render(template: &str, values: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                let key = after[..end].trim();
                out.push_str(values.get(key).map(String::as_str).unwrap_or(""));
                rest = &after[end + 2..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn render_value(value: &Value, values: &BTreeMap<String, String>) -> Value {
    match value {
        Value::String(text) => Value::String(render(text, values)),
        Value::Array(items) => Value::Array(items.iter().map(|v| render_value(v, values)).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), render_value(v, values))).collect()),
        other => other.clone(),
    }
}

pub type Notifier = std::sync::Arc<dyn Fn(Notice) + Send + Sync>;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Notice {
    Notify { routine: String, title: String, body: String },
    Approval { routine: String, approval: String, title: String, reasons: Vec<String> },
    Finished { routine: String, ok: bool },
}

pub async fn execute(
    workspace: &Path,
    routine: &Routine,
    cause: &str,
    event: Option<&Event>,
    notify: Option<&Notifier>,
) -> Result<Run> {
    crate::features::require(workspace, "automation.routines")?;
    let started = Utc::now();
    let clock = std::time::Instant::now();
    let mut values = BTreeMap::new();
    values.insert("now".to_string(), Local::now().to_rfc3339());
    values.insert("date".to_string(), Local::now().format("%Y-%m-%d").to_string());
    values.insert("routine".to_string(), routine.name.clone());
    if let Some(event) = event {
        values.insert("event.source".to_string(), event.source.clone());
        values.insert("event.subject".to_string(), event.subject.clone());
        values.insert("event.data".to_string(), event.data.to_string().chars().take(8000).collect());
    }
    let mut session = crate::security::guard::Session::default();
    if let Some(event) = event {
        session.observe(&crate::security::guard::inspect(
            &format!("{} {}", event.subject, event.data),
            crate::security::guard::Trust::External,
        ));
    }
    let actor = format!("routine:{}", routine.name);
    let mut results = Vec::new();
    let mut ok = true;
    for (index, step) in routine.steps.iter().enumerate() {
        if crate::security::guard::lockdown(workspace) {
            results.push(StepResult {
                step: index + 1,
                ok: false,
                summary: "emergency lockdown is on".into(),
                approval: None,
            });
            ok = false;
            break;
        }
        let outcome: Result<StepResult> = async {
            match step {
                Step::Connector { connector, ability, input } => {
                    let input = if input.is_null() { Value::Object(Default::default()) } else { render_value(input, &values) };
                    let invocation = crate::connectors::invoke(crate::connectors::Request { workspace, actor: &actor, connector, ability, input, mode: routine.mode, session: &session }).await?;
                    Ok(match invocation {
                        crate::connectors::Invocation::Done { output, .. } => {
                            let text = output.get("text").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| output.to_string());
                            session.observe(&crate::security::guard::inspect(&text, crate::security::guard::Trust::Connector));
                            values.insert(format!("step{}", index + 1), text.chars().take(16_000).collect());
                            StepResult { step: index + 1, ok: true, summary: format!("{connector}.{ability} completed"), approval: None }
                        }
                        crate::connectors::Invocation::NeedsApproval { approval, preview } => {
                            if let Some(notify) = notify {
                                notify(Notice::Approval { routine: routine.id.clone(), approval: approval.clone(), title: format!("{}: {}", routine.name, preview.title), reasons: preview.assessment.reasons.clone() });
                            }
                            StepResult { step: index + 1, ok: false, summary: "waiting for your approval".into(), approval: Some(approval) }
                        }
                        crate::connectors::Invocation::Refused { reason, .. } => StepResult { step: index + 1, ok: false, summary: format!("refused: {reason}"), approval: None },
                    })
                }
                Step::Flow { name, input } => {
                    let flow = crate::flow::load(workspace, name)?;
                    let input = input.as_ref().map(|i| render(i, &values));
                    let run = crate::flow::exec::run(workspace, &flow, input.as_deref()).await?;
                    Ok(StepResult { step: index + 1, ok: run.ok, summary: format!("flow {name} {}", if run.ok { "finished" } else { "failed" }), approval: None })
                }
                Step::Prompt { text, model } => {
                    let reference = match model {
                        Some(model) => model.clone(),
                        None => crate::model::adapter::default_reference(workspace)?,
                    };
                    let mut prompt = render(text, &values);
                    if let Some(event) = event {
                        prompt.push_str("\n\n");
                        prompt.push_str(&crate::security::guard::wrap(&format!("{}\n{}", event.subject, event.data), crate::security::guard::Trust::External, &event.source));
                    }
                    let system = "You are running inside a scheduled Cascade routine. Answer briefly. You cannot take actions; describe what should happen.";
                    let reply = crate::model::adapter::complete(workspace, &reference, system, &prompt).await?;
                    values.insert(format!("step{}", index + 1), reply.chars().take(16_000).collect());
                    values.insert("answer".to_string(), reply.chars().take(16_000).collect());
                    Ok(StepResult { step: index + 1, ok: true, summary: "model answered".into(), approval: None })
                }
                Step::Notify { title, body } => {
                    let title = render(title, &values);
                    let body = render(body, &values);
                    if let Some(notify) = notify {
                        notify(Notice::Notify { routine: routine.id.clone(), title: title.chars().take(200).collect(), body: body.chars().take(4000).collect() });
                    }
                    Ok(StepResult { step: index + 1, ok: true, summary: "notification shown".into(), approval: None })
                }
            }
        }
        .await;
        let result = outcome.unwrap_or_else(|error| StepResult {
            step: index + 1,
            ok: false,
            summary: crate::security::leak::Scanner::for_workspace(workspace).redact(&format!("{error:#}")).0,
            approval: None,
        });
        let stop = !result.ok;
        results.push(result);
        if stop {
            ok = false;
            break;
        }
    }
    let run = Run {
        routine: routine.id.clone(),
        name: routine.name.clone(),
        started,
        seconds: clock.elapsed().as_secs_f64(),
        cause: cause.chars().take(200).collect(),
        ok,
        steps: results,
    };
    runs_log(workspace).append(&run)?;
    mark_ran(workspace, &routine.id, started)?;
    if let Some(notify) = notify {
        notify(Notice::Finished { routine: routine.id.clone(), ok });
    }
    Ok(run)
}

pub const DRAFT_PROMPT: &str = r#"Turn the request below into one Cascade routine. Answer with JSON only, no prose, in this shape:
{"name": "...", "description": "...", "trigger": TRIGGER, "steps": [STEP, ...]}
TRIGGER is one of:
{"type": "at", "time": "HH:MM", "days": ["Mon", "Tue", ...]}   (days empty means every day)
{"type": "every", "minutes": N}
{"type": "once", "at": "RFC3339 time"}
{"type": "event", "source": "SOURCE", "filter": "optional glob"}   SOURCE is one of: app.start, file.changed, file.created, browser.page, browser.download, chat.message, webhook
STEP is one of:
{"type": "connector", "connector": "ID", "ability": "ABILITY", "input": {...}}
{"type": "prompt", "text": "what the model should write"}
{"type": "notify", "title": "...", "body": "... may use {{answer}} or {{step1}}"}
Only use these connectors and abilities:
"#;

pub fn connector_catalog(workspace: &Path) -> String {
    let mut out = String::new();
    for status in crate::connectors::status(workspace).unwrap_or_default().into_iter().filter(|s| s.enabled) {
        for ability in status.manifest.abilities.iter().filter(|a| status.granted.contains(&a.id)) {
            out.push_str(&format!("- {} / {}: {}\n", status.manifest.id, ability.id, ability.title));
        }
    }
    if out.is_empty() {
        out.push_str("- (none granted; use prompt and notify steps only)\n");
    }
    out
}

pub fn parse_draft(reply: &str) -> Result<Draft> {
    let start = reply.find('{').context("the model did not answer with a routine")?;
    let end = reply.rfind('}').context("the model did not answer with a routine")?;
    ensure!(end > start, "the model did not answer with a routine");
    let mut draft: Draft = serde_json::from_str(&reply[start..=end]).context("the model's routine is not valid")?;
    draft.mode = PermissionMode::Manual;
    Ok(draft)
}

pub async fn draft_from_prompt(workspace: &Path, reference: &str, request: &str) -> Result<Draft> {
    ensure!(!request.trim().is_empty(), "describe what the routine should do");
    let system = format!("{DRAFT_PROMPT}{}", connector_catalog(workspace));
    let reply = crate::model::adapter::complete(workspace, reference, &system, request).await?;
    let draft = parse_draft(&reply)?;
    validate(workspace, &draft)?;
    Ok(draft)
}

pub fn allowed_rate(recent: &mut Vec<std::time::Instant>) -> bool {
    let hour = std::time::Duration::from_secs(3600);
    recent.retain(|t| t.elapsed() < hour);
    if recent.len() >= MAX_RUNS_PER_HOUR {
        return false;
    }
    recent.push(std::time::Instant::now());
    true
}

pub fn describe(trigger: &Trigger) -> String {
    match trigger {
        Trigger::At { time, days } if days.is_empty() => format!("every day at {time}"),
        Trigger::At { time, days } => {
            format!("at {time} on {}", days.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(", "))
        }
        Trigger::Every { minutes } => format!("every {minutes} minutes"),
        Trigger::Once { at } => format!("once at {}", at.with_timezone(&Local).format("%Y-%m-%d %H:%M")),
        Trigger::Event { source, filter: Some(f) } => format!("when {source} matches {f}"),
        Trigger::Event { source, filter: None } => format!("when {source} happens"),
    }
}
