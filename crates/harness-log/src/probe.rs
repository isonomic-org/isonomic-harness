// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which field of a line failed to decode.
//!
//! An event decodes in one go, envelope and payload together, and the
//! error that comes back names neither the field nor, for a malformed event
//! of a known type, the real reason. Once a line has failed, this decodes
//! the envelope and the payload type its `type` names apart, and finds the
//! field whose value is at fault. It runs only on the failure path.

use harness_core::*;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{Map, Value};

/// The fields every event has.
#[derive(Deserialize)]
#[allow(dead_code)]
struct Envelope {
    session: SessionId,
    seq: Seq,
    at: Millis,
    #[serde(default)]
    turn: Option<TurnId>,
    #[serde(default)]
    step: Option<StepId>,
}

/// The field at fault in `value`, a line that did not decode as an event,
/// and why. `None` when no single field can be named.
pub(crate) fn field_error(value: &Value) -> Option<(String, String)> {
    let Value::Object(map) = value else {
        return None;
    };
    if let Some(found) = culprit::<Envelope>(map) {
        return Some(found);
    }
    match map.get("type") {
        None => return Some(("type".into(), "missing field `type`".into())),
        Some(Value::String(_)) => {}
        Some(_) => return Some(("type".into(), "not a string".into())),
    }
    let kind = map.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "session.start" => culprit::<SessionStart>(map),
        "session.status" => culprit::<SessionStatus>(map),
        "forked" => culprit::<Forked>(map),
        "system" => culprit::<System>(map),
        "turn.start" => culprit::<TurnStart>(map),
        "user" => culprit::<User>(map),
        "step.start" => culprit::<StepStart>(map),
        "assistant" => culprit::<Assistant>(map),
        "attempt" => culprit::<Attempt>(map),
        "tool.call" => culprit::<ToolCall>(map),
        "tool.result" => culprit::<ToolResult>(map),
        "approval.request" => culprit::<ApprovalRequest>(map),
        "approval.decision" => culprit::<ApprovalDecision>(map),
        "question" => culprit::<Question>(map),
        "answer" => culprit::<Answer>(map),
        "artifact" => culprit::<ArtifactEvent>(map),
        "title" => culprit::<Title>(map),
        "step.end" => culprit::<StepEnd>(map),
        "turn.end" => culprit::<TurnEnd>(map),
        "compacted" => culprit::<Compacted>(map),
        "memory" => culprit::<MemoryEvent>(map),
        _ => None,
    }
}

fn decodes<T: DeserializeOwned>(map: &Map<String, Value>) -> Result<(), String> {
    T::deserialize(Value::Object(map.clone()))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The field of `map` that keeps it from decoding as `T`, and why; `None`
/// when it decodes. A field is at fault when, without it, `map` decodes or
/// lacks only that field.
fn culprit<T: DeserializeOwned>(map: &Map<String, Value>) -> Option<(String, String)> {
    let error = decodes::<T>(map).err()?;
    if let Some(name) = missing(&error) {
        return Some((name.to_owned(), error));
    }
    for key in map.keys() {
        let mut without = map.clone();
        without.remove(key);
        match decodes::<T>(&without) {
            Ok(()) => return Some((key.clone(), error)),
            Err(e) if missing(&e) == Some(key) => return Some((key.clone(), error)),
            Err(_) => {}
        }
    }
    Some((String::new(), error))
}

/// The field a "missing field" error names.
fn missing(error: &str) -> Option<&str> {
    error.strip_prefix("missing field `")?.split('`').next()
}
