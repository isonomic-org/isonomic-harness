// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which field of a line failed to decode.
//!
//! An event decodes in one go, envelope and payload together, and the
//! error that comes back names neither the field nor, for a malformed event
//! of a known type, the real reason. Once a line has failed, this decodes
//! the envelope and the payload type its `type` names apart, and finds the
//! field whose value is at fault. It runs only on the failure path.

use harness_core::capture::{CaptureDelivered, CaptureEnd, CaptureStart, Transcript};
use harness_core::process::{ProcessEnded, ProcessStopped, ProcessTyped};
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
    probe(kind).and_then(|p| p(map))
}

/// What finds the field at fault in an event of one type.
type Probe = fn(&Map<String, Value>) -> Option<(String, String)>;

/// The probe for an event type; `None` for a type this build does not
/// know. Every type in [`EVENT_TYPES`] has one (tested below).
fn probe(kind: &str) -> Option<Probe> {
    Some(match kind {
        "session.start" => culprit::<SessionStart>,
        "session.status" => culprit::<SessionStatus>,
        "forked" => culprit::<Forked>,
        "system" => culprit::<System>,
        "turn.start" => culprit::<TurnStart>,
        "user" => culprit::<User>,
        "step.start" => culprit::<StepStart>,
        "assistant" => culprit::<Assistant>,
        "assistant.partial" => culprit::<AssistantPartial>,
        "attempt" => culprit::<Attempt>,
        "tool.call" => culprit::<ToolCall>,
        "tool.result" => culprit::<ToolResult>,
        "approval.request" => culprit::<ApprovalRequest>,
        "approval.decision" => culprit::<ApprovalDecision>,
        "question" => culprit::<Question>,
        "answer" => culprit::<Answer>,
        "artifact" => culprit::<ArtifactEvent>,
        "title" => culprit::<Title>,
        "step.end" => culprit::<StepEnd>,
        "turn.end" => culprit::<TurnEnd>,
        "compacted" => culprit::<Compacted>,
        "memory" => culprit::<MemoryEvent>,
        "capture.start" => culprit::<CaptureStart>,
        "transcript" => culprit::<Transcript>,
        "capture.gap" => culprit::<harness_core::capture::CaptureGap>,
        "capture.end" => culprit::<CaptureEnd>,
        "capture.delivered" => culprit::<CaptureDelivered>,
        "capture.redacted" => culprit::<harness_core::capture::CaptureRedacted>,
        "process.ended" => culprit::<ProcessEnded>,
        "process.stopped" => culprit::<ProcessStopped>,
        "process.typed" => culprit::<ProcessTyped>,
        "browser.person_control" => culprit::<harness_core::BrowserControl>,
        "session.rewind" => culprit::<harness_core::Rewound>,
        "feedback" => culprit::<harness_core::Feedback>,
        _ => return None,
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A new event type without a probe would fall back to the whole
    /// event's error, naming no field.
    #[test]
    fn every_event_type_has_a_probe() {
        for name in EVENT_TYPES {
            assert!(probe(name).is_some(), "no probe for {name}");
        }
        assert!(probe("later.thing").is_none());
    }

    /// Each probe reads the type it is listed for: every fixture event
    /// passes its own type's probe, and the fixtures hold every type.
    #[test]
    fn every_probe_reads_its_own_type() {
        let mut seen = std::collections::BTreeSet::new();
        for f in harness_testkit::fixtures::all() {
            for e in &f.events {
                let Value::Object(map) = serde_json::to_value(e).unwrap() else {
                    panic!("an event is an object")
                };
                let name = e.event.type_name();
                let p = probe(name).unwrap();
                assert_eq!(p(&map), None, "{}: {name}", f.name);
                seen.insert(name.to_owned());
            }
        }
        assert_eq!(seen.len(), EVENT_TYPES.len());
    }
}
