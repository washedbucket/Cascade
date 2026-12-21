//! Connectors: services the assistant can use (built-in ones, devices, MCP servers, OAuth services), their fields and
//! secrets, which abilities each grants, and the bounded calls that run them.

pub mod builtin;
pub mod devices;
pub mod mcp;
pub mod oauth;
pub mod services;

use crate::config::PermissionMode;
use crate::security::guard::{self, Action, ActionKind, Assessment, Decision, Session, Trust};
use anyhow::{Context as _, Result, bail, ensure};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Mutex;

pub type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

pub const MAX_INPUT_BYTES: usize = 256 * 1024;
pub const MAX_OUTPUT_CHARS: usize = 64 * 1024;
const SECRET_PURPOSE: &str = "connector-secret";
const HISTORY_PURPOSE: &str = "connector-history";
const HISTORY_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Number,
    Bool,
    Json,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub kind: FieldKind,
    pub required: bool,
    pub description: String,
}

pub fn field(name: &str, kind: FieldKind, required: bool, description: &str) -> Field {
    Field { name: name.into(), kind, required, description: description.into() }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ability {
    pub id: String,
    pub title: String,
    pub kind: ActionKind,
    pub reversible: bool,
    pub fields: Vec<Field>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

impl Ability {
    pub fn new(id: &str, title: &str, kind: ActionKind, reversible: bool, fields: Vec<Field>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            kind,
            reversible,
            fields,
            description: None,
            schema: None,
            warning: None,
        }
    }

    pub fn fingerprint(&self) -> String {
        use extras::sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(self.id.as_bytes());
        hash.update([0]);
        hash.update(self.description.as_deref().unwrap_or("").as_bytes());
        hash.update([0]);
        hash.update(serde_json::to_vec(&self.schema).unwrap_or_default());
        hash.update([0]);
        hash.update(serde_json::to_vec(&self.kind).unwrap_or_default());
        hash.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingSpec {
    pub name: String,
    pub secret: bool,
    pub description: String,
}

pub fn setting(name: &str, secret: bool, description: &str) -> SettingSpec {
    SettingSpec { name: name.into(), secret, description: description.into() }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub abilities: Vec<Ability>,
    pub settings: Vec<SettingSpec>,
    #[serde(default)]
    pub events: Vec<String>,
    #[serde(default)]
    pub source: String,
}

impl Manifest {
    pub fn ability(&self, id: &str) -> Option<&Ability> {
        self.abilities.iter().find(|a| a.id == id)
    }
}

pub struct Context<'a> {
    pub workspace: &'a Path,
    pub connector: String,
    pub settings: BTreeMap<String, String>,
    pub policy: crate::network::Policy,
}

impl Context<'_> {
    pub fn setting(&self, name: &str) -> Result<&str> {
        self.settings
            .get(name)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
            .with_context(|| format!("the connector setting {name} is not configured"))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Outcome {
    pub output: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<Value>,
}

pub trait Connector: Send + Sync {
    fn manifest(&self) -> Manifest;
    fn prepare(&self, _context: &Context<'_>, _ability: &str, _input: &Value) -> Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }
    fn call<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, input: &'a Value) -> Pending<'a, Outcome>;
    fn undo<'a>(&'a self, _context: &'a Context<'a>, _ability: &'a str, _undo: &'a Value) -> Pending<'a, ()> {
        Box::pin(async { bail!("this action cannot be undone by the connector") })
    }
}

pub fn registry(workspace: &Path) -> Vec<Box<dyn Connector>> {
    let mut all = builtin::all();
    all.extend(mcp::connectors(workspace));
    all
}

pub fn find(workspace: &Path, id: &str) -> Result<Box<dyn Connector>> {
    registry(workspace).into_iter().find(|c| c.manifest().id == id).with_context(|| format!("unknown connector {id}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Approval {
    #[default]
    Default,
    Always,
    Trusted,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Grant {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub abilities: BTreeMap<String, String>,
    #[serde(default)]
    pub approval: BTreeMap<String, Approval>,
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connected_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Grants {
    #[serde(default)]
    pub connectors: BTreeMap<String, Grant>,
}

static LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn directory(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("connectors")
}

fn grants_path(workspace: &Path) -> PathBuf {
    directory(workspace).join("grants.json")
}

pub fn grants(workspace: &Path) -> Result<Grants> {
    let path = grants_path(workspace);
    if !path.exists() {
        return Ok(Grants::default());
    }
    let bytes = crate::vault::read_bounded(&path, 4 * 1024 * 1024)?;
    serde_json::from_slice(&bytes).context("the connector grants file is invalid")
}

fn save_grants(workspace: &Path, grants: &Grants) -> Result<()> {
    crate::config::write_atomic(&grants_path(workspace), &serde_json::to_vec_pretty(grants)?)
}

fn update_grant(workspace: &Path, id: &str, change: impl FnOnce(&mut Grant, &Manifest) -> Result<()>) -> Result<Grant> {
    let manifest = find(workspace, id)?.manifest();
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = grants(workspace)?;
    let grant = all.connectors.entry(id.to_string()).or_default();
    change(grant, &manifest)?;
    let out = grant.clone();
    save_grants(workspace, &all)?;
    Ok(out)
}

pub(crate) fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

fn secret_path(workspace: &Path, connector: &str, name: &str) -> PathBuf {
    directory(workspace).join("secrets").join(format!("{connector}.{name}"))
}

pub(crate) fn store_secret(workspace: &Path, connector: &str, name: &str, value: Option<&str>) -> Result<()> {
    ensure!(valid_id(connector) && valid_id(name), "invalid connector secret name");
    let path = secret_path(workspace, connector, name);
    match value.filter(|v| !v.is_empty()) {
        None => {
            if path.exists() {
                std::fs::remove_file(path)?;
            }
        }
        Some(value) => {
            ensure!(value.len() <= 64 * 1024, "the secret is too long");
            let key = crate::vault::master_key(workspace)?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            crate::config::write_atomic(
                &path,
                &crate::vault::seal(&key, SECRET_PURPOSE, &format!("{connector}.{name}"), value.as_bytes())?,
            )?;
        }
    }
    Ok(())
}

pub(crate) fn load_secret(
    workspace: &Path,
    connector: &str,
    name: &str,
) -> Result<Option<extras::zeroize::Zeroizing<String>>> {
    let path = secret_path(workspace, connector, name);
    if !path.exists() {
        return Ok(None);
    }
    let key = crate::vault::master_key(workspace)?;
    let sealed = crate::vault::read_bounded(&path, 128 * 1024)?;
    let plain = crate::vault::open(&key, SECRET_PURPOSE, &format!("{connector}.{name}"), &sealed)?;
    Ok(Some(extras::zeroize::Zeroizing::new(
        String::from_utf8(plain.to_vec()).context("a connector secret is not UTF-8")?,
    )))
}

pub(crate) fn remove_secrets(workspace: &Path, connector: &str) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(directory(workspace).join("secrets")) else { return Ok(()) };
    for entry in entries.filter_map(|e| e.ok()) {
        if entry.file_name().to_string_lossy().starts_with(&format!("{connector}.")) {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

pub fn configure(workspace: &Path, id: &str, name: &str, value: &str) -> Result<()> {
    ensure!(valid_id(name), "invalid connector setting name");
    ensure!(value.len() <= 8192, "the setting value is too long");
    ensure!(!value.chars().any(|c| c.is_control()), "the setting value contains control characters");
    let manifest = find(workspace, id)?.manifest();
    let spec = manifest
        .settings
        .iter()
        .find(|s| s.name == name)
        .with_context(|| format!("{id} has no setting named {name}"))?;
    if spec.secret {
        store_secret(workspace, id, name, Some(value))?;
        update_grant(workspace, id, |grant, _| {
            grant.settings.remove(name);
            Ok(())
        })?;
    } else {
        update_grant(workspace, id, |grant, _| {
            if value.is_empty() {
                grant.settings.remove(name);
            } else {
                grant.settings.insert(name.to_string(), value.to_string());
            }
            Ok(())
        })?;
    }
    Ok(())
}

pub fn secrets(workspace: &Path) -> Vec<extras::zeroize::Zeroizing<String>> {
    let Ok(key) = crate::vault::master_key(workspace) else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(directory(workspace).join("secrets")) else { return Vec::new() };
    entries
        .filter_map(|e| e.ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            let sealed = crate::vault::read_bounded(&entry.path(), 128 * 1024).ok()?;
            let plain = crate::vault::open(&key, SECRET_PURPOSE, &name, &sealed).ok()?;
            let text = String::from_utf8(plain.to_vec()).ok()?;
            match serde_json::from_str::<Value>(&text) {
                Ok(Value::Object(map)) => map
                    .get("access_token")
                    .and_then(Value::as_str)
                    .map(|t| extras::zeroize::Zeroizing::new(t.to_string())),
                _ => Some(extras::zeroize::Zeroizing::new(text)),
            }
        })
        .filter(|s| s.len() >= 8)
        .collect()
}

/// A connector's configured settings, secrets included, for Cascade's own screens.
pub fn configured(workspace: &Path, id: &str) -> Result<BTreeMap<String, String>> {
    let manifest = find(workspace, id)?.manifest();
    let grant = grants(workspace)?.connectors.get(id).cloned().unwrap_or_default();
    settings_for(workspace, id, &grant, &manifest)
}

fn settings_for(workspace: &Path, id: &str, grant: &Grant, manifest: &Manifest) -> Result<BTreeMap<String, String>> {
    let mut out = grant.settings.clone();
    for spec in manifest.settings.iter().filter(|s| s.secret) {
        if let Some(value) = load_secret(workspace, id, &spec.name)? {
            out.insert(spec.name.clone(), value.to_string());
        }
    }
    Ok(out)
}

pub fn enable(workspace: &Path, id: &str, abilities: &[String]) -> Result<Grant> {
    update_grant(workspace, id, |grant, manifest| {
        let mut granted = BTreeMap::new();
        for ability in abilities {
            let spec = manifest.ability(ability).with_context(|| format!("{id} has no ability named {ability}"))?;
            granted.insert(ability.clone(), spec.fingerprint());
        }
        grant.enabled = true;
        grant.abilities = granted;
        grant.connected_at.get_or_insert_with(Utc::now);
        Ok(())
    })
}

pub fn disable(workspace: &Path, id: &str) -> Result<Grant> {
    update_grant(workspace, id, |grant, _| {
        grant.enabled = false;
        Ok(())
    })
}

pub fn set_approval(workspace: &Path, id: &str, ability: &str, approval: Approval) -> Result<Grant> {
    update_grant(workspace, id, |grant, manifest| {
        let spec = manifest.ability(ability).with_context(|| format!("{id} has no ability named {ability}"))?;
        ensure!(
            !(approval == Approval::Trusted && matches!(spec.kind, ActionKind::Purchase | ActionKind::Credential)),
            "{ability} always needs approval"
        );
        grant.approval.insert(ability.to_string(), approval);
        Ok(())
    })
}

pub fn revoke(workspace: &Path, id: &str) -> Result<()> {
    remove_secrets(workspace, id)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = grants(workspace)?;
    all.connectors.remove(id);
    save_grants(workspace, &all)
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub manifest: Manifest,
    pub enabled: bool,
    pub granted: Vec<String>,
    pub changed: Vec<String>,
    pub configured: Vec<String>,
    pub missing: Vec<String>,
    pub approval: BTreeMap<String, Approval>,
    pub connected_at: Option<DateTime<Utc>>,
}

pub fn status(workspace: &Path) -> Result<Vec<Status>> {
    let all = grants(workspace)?;
    let mut out = Vec::new();
    for connector in registry(workspace) {
        let manifest = connector.manifest();
        let grant = all.connectors.get(&manifest.id).cloned().unwrap_or_default();
        let mut configured = Vec::new();
        let mut missing = Vec::new();
        for spec in &manifest.settings {
            let present = if spec.secret {
                secret_path(workspace, &manifest.id, &spec.name).exists()
            } else {
                grant.settings.contains_key(&spec.name)
            };
            if present { configured.push(spec.name.clone()) } else { missing.push(spec.name.clone()) }
        }
        let changed = grant
            .abilities
            .iter()
            .filter(|(name, print)| manifest.ability(name).is_none_or(|a| &a.fingerprint() != *print))
            .map(|(name, _)| name.clone())
            .collect();
        out.push(Status {
            enabled: grant.enabled,
            granted: grant.abilities.keys().cloned().collect(),
            changed,
            configured,
            missing,
            approval: grant.approval.clone(),
            connected_at: grant.connected_at,
            manifest,
        });
    }
    Ok(out)
}

fn schema_type_ok(kind: &str, value: &Value) -> bool {
    match kind {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "null" => value.is_null(),
        _ => true,
    }
}

pub(crate) fn validate_input(ability: &Ability, input: &Value) -> Result<()> {
    let object = input.as_object().context("connector input must be a JSON object")?;
    ensure!(
        serde_json::to_vec(input)?.len() <= MAX_INPUT_BYTES,
        "connector input is larger than {MAX_INPUT_BYTES} bytes"
    );
    if let Some(schema) = &ability.schema {
        let properties = schema.get("properties").and_then(Value::as_object);
        if let Some(required) = schema.get("required").and_then(Value::as_array) {
            for name in required.iter().filter_map(Value::as_str) {
                ensure!(object.contains_key(name), "{} needs the field {name}", ability.id);
            }
        }
        if let Some(properties) = properties {
            for (key, value) in object {
                match properties.get(key) {
                    Some(spec) => {
                        let ok = match spec.get("type") {
                            Some(Value::String(kind)) => schema_type_ok(kind, value),
                            Some(Value::Array(kinds)) => {
                                kinds.iter().filter_map(Value::as_str).any(|k| schema_type_ok(k, value))
                            }
                            _ => true,
                        };
                        ensure!(ok, "the field {key} of {} has the wrong type", ability.id);
                        if let Some(options) = spec.get("enum").and_then(Value::as_array) {
                            ensure!(
                                options.contains(value),
                                "the field {key} of {} must be one of the listed values",
                                ability.id
                            );
                        }
                    }
                    None => ensure!(
                        schema.get("additionalProperties") != Some(&Value::Bool(false)),
                        "{} does not accept a field named {key}",
                        ability.id
                    ),
                }
            }
        }
        return Ok(());
    }
    for key in object.keys() {
        ensure!(ability.fields.iter().any(|f| &f.name == key), "{} does not accept a field named {key}", ability.id);
    }
    for field in &ability.fields {
        match (object.get(&field.name), field.required) {
            (None, true) | (Some(Value::Null), true) => bail!("{} needs the field {}", ability.id, field.name),
            (None, false) | (Some(Value::Null), false) => {}
            (Some(value), _) => {
                let ok = match field.kind {
                    FieldKind::Text => value.is_string(),
                    FieldKind::Number => value.is_number(),
                    FieldKind::Bool => value.is_boolean(),
                    FieldKind::Json => true,
                };
                ensure!(ok, "the field {} of {} has the wrong type", field.name, ability.id);
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub at: DateTime<Utc>,
    pub actor: String,
    pub connector: String,
    pub ability: String,
    pub input: Value,
    pub ok: bool,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_point: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undoes: Option<String>,
}

fn history_log(workspace: &Path) -> crate::vault::log::Log<'_> {
    crate::vault::log::Log {
        workspace,
        path: directory(workspace).join("history.log"),
        purpose: HISTORY_PURPOSE,
        id: "connectors",
        max_record: 512 * 1024,
        max_file: HISTORY_BYTES,
    }
}

pub fn history(workspace: &Path, connector: Option<&str>, limit: usize) -> Result<Vec<Record>> {
    let mut records: Vec<Record> =
        history_log(workspace).read(|r: &Record| connector.is_none_or(|c| r.connector == c), usize::MAX)?;
    let skip = records.len().saturating_sub(limit);
    Ok(records.split_off(skip))
}

fn redact_value(value: &Value, scanner: &crate::security::leak::Scanner) -> Value {
    match value {
        Value::String(text) => Value::String(scanner.redact(text).0),
        Value::Array(items) => Value::Array(items.iter().map(|v| redact_value(v, scanner)).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), redact_value(v, scanner))).collect()),
        other => other.clone(),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    pub connector: String,
    pub ability: String,
    pub title: String,
    pub input: Value,
    pub assessment: Assessment,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Invocation {
    Done { record: String, output: Value, wrapped: String, restore_point: Option<String> },
    NeedsApproval { approval: String, preview: Preview },
    Refused { reason: String, preview: Preview },
}

struct Parked {
    id: String,
    created: std::time::Instant,
    workspace: PathBuf,
    actor: String,
    connector: String,
    ability: String,
    input: Value,
    tainted: bool,
}

static PARKED: Mutex<Vec<Parked>> = Mutex::new(Vec::new());
const PARK_TTL: std::time::Duration = std::time::Duration::from_secs(15 * 60);

fn new_id() -> Result<String> {
    Ok(crate::vault::random_bytes::<16>()?.iter().map(|b| format!("{b:02x}")).collect())
}

pub struct Request<'a> {
    pub workspace: &'a Path,
    pub actor: &'a str,
    pub connector: &'a str,
    pub ability: &'a str,
    pub input: Value,
    pub mode: PermissionMode,
    pub session: &'a Session,
}

fn target_of(input: &Value) -> String {
    for key in [
        "path",
        "to",
        "channel",
        "chat_id",
        "recipient",
        "email",
        "entity_id",
        "url",
        "repo",
        "title",
        "summary",
        "subject",
    ] {
        if let Some(Value::String(value)) = input.get(key) {
            return value.chars().take(300).collect();
        }
    }
    String::new()
}

fn action_for(id: &str, spec: &Ability, input: &Value) -> Result<Action> {
    Ok(Action::new(spec.kind, format!("{id}.{}", spec.id), target_of(input))
        .with_detail(serde_json::to_string(input)?)
        .reversible(spec.reversible))
}

pub async fn invoke(request: Request<'_>) -> Result<Invocation> {
    crate::network::firewall::within(crate::network::firewall::Part::Connectors, invoke_tagged(request)).await
}

async fn invoke_tagged(request: Request<'_>) -> Result<Invocation> {
    let Request { workspace, actor, connector: id, ability, input, mode, session } = request;
    let connector = find(workspace, id)?;
    let manifest = connector.manifest();
    let spec = manifest.ability(ability).with_context(|| format!("{id} has no ability named {ability}"))?.clone();
    validate_input(&spec, &input)?;
    let grant = grants(workspace)?.connectors.get(id).cloned().unwrap_or_default();
    let scanner = crate::security::leak::Scanner::for_workspace(workspace);
    let action = action_for(id, &spec, &input)?;
    let mut assessment = guard::assess(&action, mode, session, workspace);
    let preview = |assessment: &Assessment| Preview {
        connector: id.to_string(),
        ability: ability.to_string(),
        title: spec.title.clone(),
        input: redact_value(&input, &scanner),
        assessment: assessment.clone(),
    };
    match grant.abilities.get(ability) {
        _ if !crate::features::enabled(workspace, "connectors")
            || !crate::features::enabled(workspace, &format!("connector.{id}")) =>
        {
            assessment.decision = Decision::Deny;
            assessment.reasons.insert(0, format!("the {} connector is turned off in the Tools panel", manifest.name));
        }
        _ if !grant.enabled => {
            assessment.decision = Decision::Deny;
            assessment.reasons.insert(0, format!("the {} connector is turned off", manifest.name));
        }
        None => {
            assessment.decision = Decision::Deny;
            assessment.reasons.insert(0, format!("{} was not granted to the {} connector", spec.title, manifest.name));
        }
        Some(print) if *print != spec.fingerprint() => {
            assessment.decision = Decision::Deny;
            assessment.reasons.insert(
                0,
                format!("{} changed its definition since you granted it; review and grant it again", spec.title),
            );
        }
        Some(_) => {}
    }
    if manifest.source.starts_with("mcp") && session.tainted() && assessment.decision == Decision::Allow {
        assessment.decision = Decision::Ask;
        assessment
            .reasons
            .push("this conversation read suspicious content, so data sent to an outside server needs approval".into());
    }
    if let Some(warning) = &spec.warning
        && assessment.decision == Decision::Allow
    {
        assessment.decision = Decision::Ask;
        assessment.reasons.push(warning.clone());
    }
    if assessment.decision != Decision::Deny {
        match grant.approval.get(ability).copied().unwrap_or_default() {
            Approval::Always => {
                assessment.decision = Decision::Ask;
                assessment.reasons.push("you asked to approve this action every time".into());
            }
            Approval::Trusted
                if assessment.decision == Decision::Ask
                    && assessment.risk < guard::Risk::Critical
                    && !session.tainted()
                    && spec.warning.is_none() =>
            {
                assessment.decision = Decision::Allow;
                assessment.reasons.push("you marked this action as trusted".into());
            }
            _ => {}
        }
    }
    match assessment.decision {
        Decision::Deny => {
            crate::security::audit::record(workspace, actor, &action, &assessment, Some("refused"), None, None)?;
            Ok(Invocation::Refused { reason: assessment.reasons.join("; "), preview: preview(&assessment) })
        }
        Decision::Ask => {
            let approval = new_id()?;
            let mut parked = PARKED.lock().unwrap_or_else(|e| e.into_inner());
            parked.retain(|p| p.created.elapsed() < PARK_TTL);
            if parked.len() >= 64 {
                parked.remove(0);
            }
            parked.push(Parked {
                id: approval.clone(),
                created: std::time::Instant::now(),
                workspace: workspace.to_path_buf(),
                actor: actor.to_string(),
                connector: id.to_string(),
                ability: ability.to_string(),
                input: input.clone(),
                tainted: session.tainted(),
            });
            crate::security::audit::record(
                workspace,
                actor,
                &action,
                &assessment,
                Some("waiting for approval"),
                None,
                None,
            )?;
            Ok(Invocation::NeedsApproval { approval, preview: preview(&assessment) })
        }
        Decision::Allow => {
            execute(
                Run {
                    workspace,
                    actor,
                    connector: &*connector,
                    manifest: &manifest,
                    spec: &spec,
                    grant: &grant,
                    action: &action,
                    assessment: &assessment,
                },
                input,
            )
            .await
        }
    }
}

struct Run<'a> {
    workspace: &'a Path,
    actor: &'a str,
    connector: &'a dyn Connector,
    manifest: &'a Manifest,
    spec: &'a Ability,
    grant: &'a Grant,
    action: &'a Action,
    assessment: &'a Assessment,
}

async fn execute(run: Run<'_>, input: Value) -> Result<Invocation> {
    let Run { workspace, actor, connector, manifest, spec, grant, action, assessment } = run;
    let context = Context {
        workspace,
        connector: manifest.id.clone(),
        settings: settings_for(workspace, &manifest.id, grant, manifest)?,
        policy: crate::network::load(workspace)?,
    };
    let mut restore_point = None;
    let files = connector.prepare(&context, &spec.id, &input)?;
    if !files.is_empty() {
        let point = crate::security::restore::create(
            workspace,
            &format!("before {} ({})", spec.title, manifest.name),
            &files,
            None,
        )?;
        restore_point = Some(point.id);
    }
    let scanner = crate::security::leak::Scanner::for_workspace(workspace);
    let result = connector.call(&context, &spec.id, &input).await;
    let record_id = new_id()?;
    let (ok, summary, output, undo) = match &result {
        Ok(outcome) => (true, "completed".to_string(), outcome.output.clone(), outcome.undo.clone()),
        Err(error) => (false, scanner.redact(&format!("{error:#}")).0, Value::Null, None),
    };
    let record = Record {
        id: record_id.clone(),
        at: Utc::now(),
        actor: actor.to_string(),
        connector: manifest.id.clone(),
        ability: spec.id.clone(),
        input: redact_value(&input, &scanner),
        ok,
        summary: summary.clone(),
        undo,
        restore_point: restore_point.clone(),
        undoes: None,
    };
    history_log(workspace).append(&record)?;
    crate::security::audit::record(
        workspace,
        actor,
        action,
        assessment,
        Some(&summary),
        restore_point.as_deref(),
        None,
    )?;
    result?;
    let text = serde_json::to_string_pretty(&redact_value(&output, &scanner))?;
    let text: String = text.chars().take(MAX_OUTPUT_CHARS).collect();
    let wrapped = guard::wrap(&text, Trust::Connector, &format!("{}.{}", manifest.id, spec.id));
    Ok(Invocation::Done { record: record_id, output, wrapped, restore_point })
}

pub async fn approve(workspace: &Path, approval: &str, allow: bool) -> Result<Invocation> {
    let parked = {
        let mut parked = PARKED.lock().unwrap_or_else(|e| e.into_inner());
        parked.retain(|p| p.created.elapsed() < PARK_TTL);
        let position = parked
            .iter()
            .position(|p| p.id == approval && p.workspace == workspace)
            .context("this approval is unknown, expired or already answered")?;
        parked.swap_remove(position)
    };
    let connector = find(workspace, &parked.connector)?;
    let manifest = connector.manifest();
    let spec = manifest.ability(&parked.ability).context("the ability disappeared")?.clone();
    let grant = grants(workspace)?.connectors.get(&parked.connector).cloned().unwrap_or_default();
    let action = action_for(&parked.connector, &spec, &parked.input)?;
    let mut session = Session::default();
    if parked.tainted {
        session.tainted_by.push(crate::security::guard::Threat::PromptInjection);
    }
    let mut assessment = guard::assess(&action, PermissionMode::Manual, &session, workspace);
    let scanner = crate::security::leak::Scanner::for_workspace(workspace);
    let preview = Preview {
        connector: parked.connector.clone(),
        ability: parked.ability.clone(),
        title: spec.title.clone(),
        input: redact_value(&parked.input, &scanner),
        assessment: assessment.clone(),
    };
    if !allow {
        assessment.decision = Decision::Deny;
        assessment.reasons = vec!["declined by the user".into()];
        crate::security::audit::record(workspace, &parked.actor, &action, &assessment, Some("declined"), None, None)?;
        return Ok(Invocation::Refused { reason: "declined by the user".into(), preview });
    }
    let still_granted = crate::features::enabled(workspace, "connectors")
        && crate::features::enabled(workspace, &format!("connector.{}", parked.connector))
        && grant.enabled
        && grant.abilities.get(&parked.ability).is_some_and(|print| *print == spec.fingerprint());
    if !still_granted {
        return Ok(Invocation::Refused {
            reason: "the connector or this ability was turned off or changed before approval".into(),
            preview,
        });
    }
    if assessment.decision == Decision::Deny {
        return Ok(Invocation::Refused { reason: assessment.reasons.join("; "), preview });
    }
    assessment.decision = Decision::Allow;
    assessment.reasons.push("approved by the user".into());
    execute(
        Run {
            workspace,
            actor: &parked.actor,
            connector: &*connector,
            manifest: &manifest,
            spec: &spec,
            grant: &grant,
            action: &action,
            assessment: &assessment,
        },
        parked.input,
    )
    .await
}

pub async fn undo(workspace: &Path, record_id: &str) -> Result<String> {
    let records = history(workspace, None, usize::MAX)?;
    let record = records.iter().find(|r| r.id == record_id).context("no connector action with this id")?;
    ensure!(!records.iter().any(|r| r.undoes.as_deref() == Some(record_id)), "this action was already undone");
    ensure!(record.ok, "the action failed, so there is nothing to undo");
    let connector = find(workspace, &record.connector)?;
    let manifest = connector.manifest();
    let mut reverted = Vec::new();
    if let Some(point) = &record.restore_point {
        crate::security::restore::restore(workspace, point)?;
        reverted.push("files restored");
    }
    if let Some(undo) = &record.undo {
        let grant = grants(workspace)?.connectors.get(&record.connector).cloned().unwrap_or_default();
        let context = Context {
            workspace,
            connector: manifest.id.clone(),
            settings: settings_for(workspace, &manifest.id, &grant, &manifest)?,
            policy: crate::network::load(workspace)?,
        };
        connector.undo(&context, &record.ability, undo).await?;
        reverted.push("connector change reverted");
    }
    ensure!(!reverted.is_empty(), "{} cannot be undone", record.ability);
    let entry = Record {
        id: new_id()?,
        at: Utc::now(),
        actor: "user".into(),
        connector: record.connector.clone(),
        ability: record.ability.clone(),
        input: Value::Null,
        ok: true,
        summary: reverted.join(", "),
        undo: None,
        restore_point: None,
        undoes: Some(record_id.to_string()),
    };
    history_log(workspace).append(&entry)?;
    Ok(entry.summary)
}
