//! `cascade-bridge acp`: Cascade as an Agent Client Protocol agent. JetBrains IDEs (AI Assistant) and Zed start it
//! and talk JSON-RPC, one message per line, over its standard input and output.
//!
//! One prompt is answered at a time, so a `session/cancel` is only read once the running answer is over.

use crate::chat;
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, Write};

#[derive(Default)]
struct State {
    /// The conversation of each session, in the API's message format.
    sessions: HashMap<String, Vec<Value>>,
    next: u32,
}

enum Step {
    Reply(Value),
    /// The session's history ends with the user's turn; the answer has to be asked for.
    Prompt {
        id: Value,
        session: String,
    },
    Skip,
}

fn success(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn failure(id: &Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// The text of a prompt: written text, files the IDE embedded, and the addresses of the ones it only linked.
fn text_of(blocks: &Value) -> String {
    blocks
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|block| match block["type"].as_str()? {
            "text" => block["text"].as_str().map(str::to_string),
            "resource" => block["resource"]["text"]
                .as_str()
                .map(|text| format!("{}:\n{text}", block["resource"]["uri"].as_str().unwrap_or("file"))),
            "resource_link" => block["uri"].as_str().map(str::to_string),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn step(state: &mut State, message: &Value) -> Step {
    let id = &message["id"];
    // Notifications (`session/cancel`) have no id and get no answer.
    if id.is_null() {
        return Step::Skip;
    }
    match message["method"].as_str() {
        Some("initialize") => Step::Reply(success(
            id,
            json!({
                "protocolVersion": 1,
                "agentCapabilities": { "loadSession": false, "promptCapabilities": { "embeddedContext": true } },
                "authMethods": [],
            }),
        )),
        Some("session/new") => {
            state.next += 1;
            let session = format!("cascade-{}", state.next);
            state.sessions.insert(session.clone(), Vec::new());
            Step::Reply(success(id, json!({ "sessionId": session })))
        }
        Some("session/prompt") => {
            let session = message["params"]["sessionId"].as_str().unwrap_or("");
            let Some(history) = state.sessions.get_mut(session) else {
                return Step::Reply(failure(id, -32602, "unknown session"));
            };
            history.push(json!({ "role": "user", "content": text_of(&message["params"]["prompt"]) }));
            Step::Prompt { id: id.clone(), session: session.to_string() }
        }
        _ => Step::Reply(failure(id, -32601, "method not found")),
    }
}

/// The answer as the two messages a client expects: the text, then the end of the turn.
fn answer_messages(id: &Value, session: &str, text: &str) -> [Value; 2] {
    [
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": session,
                "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } },
            },
        }),
        success(id, json!({ "stopReason": "end_turn" })),
    ]
}

fn send(message: &Value) -> Result<()> {
    let mut output = std::io::stdout().lock();
    writeln!(output, "{message}")?;
    output.flush()?;
    Ok(())
}

pub async fn serve() -> Result<()> {
    let mut state = State::default();
    for line in std::io::stdin().lock().lines() {
        let Ok(message) = serde_json::from_str::<Value>(&line?) else { continue };
        match step(&mut state, &message) {
            Step::Reply(reply) => send(&reply)?,
            Step::Skip => {}
            Step::Prompt { id, session } => {
                let history = Value::Array(state.sessions[&session].clone());
                let text = match chat(history, None).await {
                    Ok(text) => {
                        state
                            .sessions
                            .get_mut(&session)
                            .map(|h| h.push(json!({ "role": "assistant", "content": text })));
                        text
                    }
                    Err(e) => {
                        // The failed turn is forgotten, so the next question does not follow two user turns.
                        state.sessions.get_mut(&session).map(|h| h.pop());
                        format!("Cascade could not answer: {e:#}")
                    }
                };
                for reply in answer_messages(&id, &session, &text) {
                    send(&reply)?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(state: &mut State, message: Value) -> Value {
        match step(state, &message) {
            Step::Reply(reply) => reply,
            _ => panic!("expected a direct reply"),
        }
    }

    #[test]
    fn opens_a_session_and_queues_the_prompt() {
        let mut state = State::default();
        let init = call(
            &mut state,
            json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": 1 } }),
        );
        assert_eq!(init["result"]["protocolVersion"], 1);
        let new = call(
            &mut state,
            json!({ "jsonrpc": "2.0", "id": 1, "method": "session/new", "params": { "cwd": "/", "mcpServers": [] } }),
        );
        let session = new["result"]["sessionId"].as_str().unwrap().to_string();
        let prompt = json!({ "jsonrpc": "2.0", "id": 2, "method": "session/prompt", "params": { "sessionId": session, "prompt": [
            { "type": "text", "text": "why?" },
            { "type": "resource", "resource": { "uri": "file:///a.rs", "text": "fn a() {}" } },
        ] } });
        let Step::Prompt { id, .. } = step(&mut state, &prompt) else { panic!("expected a prompt") };
        assert_eq!(id, 2);
        assert_eq!(state.sessions[&session][0]["content"], "why?\n\nfile:///a.rs:\nfn a() {}");
        let [chunk, end] = answer_messages(&id, &session, "because");
        assert_eq!(chunk["params"]["update"]["content"]["text"], "because");
        assert_eq!(end["result"]["stopReason"], "end_turn");
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        let mut state = State::default();
        let unknown = call(
            &mut state,
            json!({ "jsonrpc": "2.0", "id": 3, "method": "session/prompt", "params": { "sessionId": "x", "prompt": [] } }),
        );
        assert_eq!(unknown["error"]["code"], -32602);
        let method = call(&mut state, json!({ "jsonrpc": "2.0", "id": 4, "method": "fs/nothing" }));
        assert_eq!(method["error"]["code"], -32601);
        assert!(matches!(step(&mut state, &json!({ "jsonrpc": "2.0", "method": "session/cancel" })), Step::Skip));
    }
}
