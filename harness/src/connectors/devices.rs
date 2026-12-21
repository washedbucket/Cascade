//! Connectors for things in the home and the phone network: Home Assistant (changes undoable, unlocking always asks)
//! and Twilio (texts and calls always ask and reach only allowed numbers).

use super::{Ability, Connector, Context, FieldKind, Manifest, Outcome, Pending, field, setting};
use crate::security::guard::ActionKind;
use anyhow::{Context as _, Result, bail, ensure};
use netwrd::compat::Method;
use serde_json::{Map, Value, json};

fn text<'a>(input: &'a Value, name: &str) -> Result<&'a str> {
    input
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .with_context(|| format!("the field {name} is missing"))
}

fn entity(input: &Value) -> Result<&str> {
    let id = text(input, "entity_id")?;
    ensure!(
        id.len() <= 128
            && id.contains('.')
            && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.'),
        "{id} is not a Home Assistant entity id"
    );
    Ok(id)
}

fn domain_of(entity: &str) -> &str {
    entity.split('.').next().unwrap_or("")
}

pub const SECURITY_SERVICES: &[&str] = &[
    "lock.unlock",
    "lock.open",
    "alarm_control_panel.alarm_disarm",
    "cover.open_cover",
    "cover.toggle",
    "garage_door.open",
];
const SERVICE_DOMAINS: &[&str] = &[
    "light",
    "switch",
    "fan",
    "climate",
    "cover",
    "media_player",
    "scene",
    "script",
    "input_boolean",
    "humidifier",
    "vacuum",
    "lock",
    "alarm_control_panel",
    "water_heater",
    "button",
    "number",
    "select",
];
const RESTORED: &[&str] = &[
    "brightness",
    "color_temp_kelvin",
    "rgb_color",
    "percentage",
    "temperature",
    "target_temp_high",
    "target_temp_low",
    "hvac_mode",
    "position",
    "volume_level",
];

pub struct HomeAssistant;

impl HomeAssistant {
    fn base(context: &Context<'_>) -> Result<(netwrd::compat::Url, crate::network::Destination)> {
        let url = netwrd::compat::Url::parse(context.setting("url")?.trim_end_matches('/'))
            .context("the Home Assistant address is not a URL")?;
        let destination = super::mcp::destination_for(&url)?;
        Ok((url, destination))
    }

    async fn request(context: &Context<'_>, method: Method, path: &str, body: Option<&Value>) -> Result<Value> {
        let (base, destination) = Self::base(context)?;
        let url = base.join(path)?;
        let token = context.setting("token")?;
        crate::network::request_json(&context.policy, destination, method, url.as_str(), body, Some(token))
            .await
            .map_err(|e| anyhow::anyhow!("{}", format!("{e:#}").replace(token, "[token]")))
    }

    async fn snapshot(context: &Context<'_>, entity: &str) -> Result<Value> {
        let state = Self::request(context, Method::GET, &format!("api/states/{entity}"), None).await?;
        let attributes = state.get("attributes").and_then(Value::as_object).cloned().unwrap_or_default();
        let kept: Map<String, Value> = attributes.into_iter().filter(|(k, _)| RESTORED.contains(&k.as_str())).collect();
        Ok(
            json!({ "entity_id": entity, "state": state.get("state").cloned().unwrap_or(Value::Null), "attributes": kept }),
        )
    }

    fn service_of(domain: &str, service: &str) -> Result<()> {
        ensure!(SERVICE_DOMAINS.contains(&domain), "Cascade does not control {domain} devices");
        ensure!(
            !service.is_empty() && service.len() <= 64 && service.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
            "invalid service name"
        );
        Ok(())
    }
}

impl Connector for HomeAssistant {
    fn manifest(&self) -> Manifest {
        let target = || field("entity_id", FieldKind::Text, true, "entity id such as light.kitchen");
        let mut security = Ability::new(
            "security",
            "Unlock, disarm or open",
            ActionKind::Credential,
            true,
            vec![
                target(),
                field(
                    "service",
                    FieldKind::Text,
                    true,
                    "one of lock.unlock, lock.open, alarm_control_panel.alarm_disarm, cover.open_cover",
                ),
            ],
        );
        security.warning = Some("Opens a lock, alarm or garage. Cascade always asks you first, in every mode.".into());
        Manifest {
            id: "home_assistant".into(),
            name: "Home Assistant".into(),
            category: "smart home".into(),
            description: "See and control the lights, climate, covers and media in your Home Assistant, with an undo that restores the previous state.".into(),
            abilities: vec![
                Ability::new("states", "List devices", ActionKind::Read, false, vec![field("domain", FieldKind::Text, false, "only this kind, such as light")]),
                Ability::new("state", "Read one device", ActionKind::Read, false, vec![target()]),
                Ability::new("turn_on", "Turn on", ActionKind::Connector, true, vec![target(), field("data", FieldKind::Json, false, "extra settings such as brightness")]),
                Ability::new("turn_off", "Turn off", ActionKind::Connector, true, vec![target()]),
                Ability::new("set", "Change a setting", ActionKind::Connector, true, vec![target(), field("service", FieldKind::Text, true, "service such as climate.set_temperature"), field("data", FieldKind::Json, false, "service data")]),
                security,
            ],
            settings: vec![setting("url", false, "address such as http://homeassistant.local:8123"), setting("token", true, "long-lived access token")],
            events: Vec::new(),
            source: "builtin".into(),
        }
    }

    fn call<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, input: &'a Value) -> Pending<'a, Outcome> {
        Box::pin(async move {
            match ability {
                "states" => {
                    let all = Self::request(context, Method::GET, "api/states", None).await?;
                    let wanted = input.get("domain").and_then(Value::as_str).unwrap_or("");
                    let items: Vec<Value> = all.as_array().cloned().unwrap_or_default().into_iter().filter(|s| wanted.is_empty() || s["entity_id"].as_str().is_some_and(|e| domain_of(e) == wanted)).take(500).map(|s| json!({ "entity_id": s["entity_id"], "state": s["state"], "name": s["attributes"]["friendly_name"] })).collect();
                    Ok(Outcome { output: json!({ "devices": items }), undo: None })
                }
                "state" => Ok(Outcome { output: Self::snapshot(context, entity(input)?).await?, undo: None }),
                "turn_on" | "turn_off" | "set" | "security" => {
                    let target = entity(input)?;
                    let (domain, service) = match ability {
                        "turn_on" => (domain_of(target).to_string(), "turn_on".to_string()),
                        "turn_off" => (domain_of(target).to_string(), "turn_off".to_string()),
                        _ => {
                            let full = text(input, "service")?;
                            let (d, s) = full.split_once('.').context("write the service as domain.service")?;
                            (d.to_string(), s.to_string())
                        }
                    };
                    Self::service_of(&domain, &service)?;
                    let full = format!("{domain}.{service}");
                    let dangerous = SECURITY_SERVICES.contains(&full.as_str())
                        || (domain == "cover" && target.contains("garage") && service != "close_cover")
                        || (domain == "lock" && service != "lock");
                    ensure!(
                        dangerous == (ability == "security"),
                        "{}",
                        if dangerous {
                            format!("{full} opens a lock, alarm or garage; use the Unlock, disarm or open ability")
                        } else {
                            "that is not a lock, alarm or garage action".to_string()
                        }
                    );
                    ensure!(
                        domain_of(target) == domain || matches!(domain.as_str(), "scene" | "script"),
                        "{full} does not apply to {target}"
                    );
                    let before = Self::snapshot(context, target).await.ok();
                    let mut data = input.get("data").and_then(Value::as_object).cloned().unwrap_or_default();
                    data.insert("entity_id".into(), Value::String(target.to_string()));
                    Self::request(
                        context,
                        Method::POST,
                        &format!("api/services/{domain}/{service}"),
                        Some(&Value::Object(data)),
                    )
                    .await?;
                    Ok(Outcome { output: json!({ "done": full, "entity_id": target }), undo: before })
                }
                other => bail!("unknown ability {other}"),
            }
        })
    }

    fn undo<'a>(&'a self, context: &'a Context<'a>, _ability: &'a str, undo: &'a Value) -> Pending<'a, ()> {
        Box::pin(async move {
            let target = entity(undo)?;
            let domain = domain_of(target);
            let state = undo.get("state").and_then(Value::as_str).unwrap_or("");
            let attributes = undo.get("attributes").and_then(Value::as_object).cloned().unwrap_or_default();
            let mut data = Map::new();
            data.insert("entity_id".into(), Value::String(target.to_string()));
            let service = match (domain, state) {
                ("climate", _) => {
                    if let Some(mode) = attributes.get("hvac_mode").or_else(|| Some(&undo["state"])) {
                        let body = json!({ "entity_id": target, "hvac_mode": mode });
                        Self::request(context, Method::POST, "api/services/climate/set_hvac_mode", Some(&body)).await?;
                    }
                    for key in ["temperature", "target_temp_high", "target_temp_low"] {
                        if let Some(value) = attributes.get(key).filter(|v| !v.is_null()) {
                            data.insert(key.into(), value.clone());
                        }
                    }
                    if data.len() == 1 {
                        return Ok(());
                    }
                    "set_temperature"
                }
                ("cover", _) => {
                    if let Some(position) = attributes.get("position").filter(|v| !v.is_null()) {
                        data.insert("position".into(), position.clone());
                        "set_cover_position"
                    } else if state == "open" {
                        "open_cover"
                    } else {
                        "close_cover"
                    }
                }
                ("lock", "locked") => "lock",
                ("lock", _) => bail!("Cascade never unlocks as an undo; unlock it yourself if you need to"),
                ("alarm_control_panel", _) => {
                    bail!("alarm changes are not undone automatically; set the alarm yourself")
                }
                (_, "on") | (_, "playing") => {
                    for key in ["brightness", "color_temp_kelvin", "rgb_color", "percentage"] {
                        if let Some(value) = attributes.get(key).filter(|v| !v.is_null()) {
                            data.insert(key.into(), value.clone());
                        }
                    }
                    "turn_on"
                }
                (_, "off") | (_, "idle") | (_, "paused") | (_, "standby") => "turn_off",
                _ => bail!("the earlier state {state} of {target} cannot be restored"),
            };
            Self::service_of(domain, service)?;
            Self::request(
                context,
                Method::POST,
                &format!("api/services/{domain}/{service}"),
                Some(&Value::Object(data)),
            )
            .await?;
            Ok(())
        })
    }
}

pub struct Twilio;

impl Twilio {
    fn number(value: &str) -> Result<&str> {
        let value = value.trim();
        ensure!(
            value.starts_with('+') && (8..=16).contains(&value.len()) && value[1..].bytes().all(|b| b.is_ascii_digit()),
            "{value} is not a phone number in +country format"
        );
        Ok(value)
    }

    async fn post(context: &Context<'_>, resource: &str, form: &[(&str, String)]) -> Result<Value> {
        let sid = context.setting("account_sid")?;
        ensure!(
            sid.len() == 34 && sid.starts_with("AC") && sid.bytes().all(|b| b.is_ascii_alphanumeric()),
            "the account SID has an invalid format"
        );
        let token = context.setting("auth_token")?;
        let url =
            netwrd::compat::Url::parse(&format!("https://api.twilio.com/2010-04-01/Accounts/{sid}/{resource}.json"))?;
        crate::network::check_url(&context.policy, &url, crate::network::Destination::Public)?;
        let response = crate::network::client(crate::network::Destination::Public)
            .post(url)
            .basic_auth(sid, Some(token))
            .form(form)
            .timeout(std::time::Duration::from_secs(30))
            .send()
            .await?;
        let bytes = crate::network::read_limited(crate::network::ensure_success(response).await?, 1 << 20).await?;
        Ok(serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    fn allowed(context: &Context<'_>, to: &str) -> Result<()> {
        let list = context.setting("allowed_numbers")?;
        ensure!(list.split(',').any(|n| n.trim() == to), "{to} is not in the allowed numbers list");
        Ok(())
    }
}

impl Connector for Twilio {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "twilio".into(),
            name: "Phone (Twilio)".into(),
            category: "messaging".into(),
            description: "Send text messages and place calls that read a message aloud, from your Twilio number to numbers you allow.".into(),
            abilities: vec![
                Ability::new("text", "Send a text message", ActionKind::Send, false, vec![field("to", FieldKind::Text, true, "phone number in +country format"), field("body", FieldKind::Text, true, "message text")]),
                Ability::new("call", "Call and read a message", ActionKind::Send, false, vec![field("to", FieldKind::Text, true, "phone number in +country format"), field("message", FieldKind::Text, true, "what the call says")]),
            ],
            settings: vec![setting("account_sid", false, "account SID"), setting("auth_token", true, "auth token"), setting("from", false, "your Twilio number"), setting("allowed_numbers", false, "comma separated numbers Cascade may contact")],
            events: Vec::new(),
            source: "builtin".into(),
        }
    }

    fn call<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, input: &'a Value) -> Pending<'a, Outcome> {
        Box::pin(async move {
            let to = Self::number(text(input, "to")?)?;
            Self::allowed(context, to)?;
            let from = Self::number(context.setting("from")?)?.to_string();
            let token = context.setting("auth_token")?.to_string();
            let reply = match ability {
                "text" => {
                    let body = text(input, "body")?;
                    ensure!(body.chars().count() <= 1600, "a text holds at most 1600 characters");
                    Self::post(context, "Messages", &[("To", to.into()), ("From", from), ("Body", body.into())]).await
                }
                "call" => {
                    let message = text(input, "message")?;
                    ensure!(message.chars().count() <= 1000, "a call message holds at most 1000 characters");
                    let escaped = message.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                    Self::post(
                        context,
                        "Calls",
                        &[
                            ("To", to.into()),
                            ("From", from),
                            ("Twiml", format!("<Response><Say>{escaped}</Say></Response>")),
                        ],
                    )
                    .await
                }
                other => bail!("unknown ability {other}"),
            }
            .map_err(|e| anyhow::anyhow!("{}", format!("{e:#}").replace(&token, "[auth token]")))?;
            Ok(Outcome { output: json!({ "sent": true, "sid": reply.get("sid") }), undo: None })
        })
    }
}
