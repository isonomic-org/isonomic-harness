// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! One-step migrations between schema versions.
//!
//! Version 0 is the pre-release draft: `kind` instead of `type`, underscores
//! instead of dots in type names, `ts` instead of `at`, and plain `text`
//! where v1 has content blocks. Each function moves one event exactly one
//! version forward.
//!
//! A migration never makes up a value: a version 0 event without its
//! `ts`, its `kind`, or the `text` (and for a reply the `stop`) that v1
//! needs is refused with [`StepError::Missing`], naming the field.

use serde_json::{json, Map, Value};

/// Why an event could not be moved one version forward.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepError {
    /// There is no migration from this version.
    NoMigration(u32),
    /// The event lacks a value the newer version needs and the migration
    /// cannot read from it: the field, as the older version names it.
    Missing(&'static str),
}

/// Move one event from `from` to `from + 1`. `None` when there is no
/// migration from that version or the event cannot be moved
/// ([`step_checked`] says which).
pub fn step(from: u32, event: Value) -> Option<Value> {
    step_checked(from, event).ok()
}

/// Move one event from `from` to `from + 1`, or say why not.
pub fn step_checked(from: u32, event: Value) -> Result<Value, StepError> {
    match from {
        0 => v0_to_v1(event),
        _ => Err(StepError::NoMigration(from)),
    }
}

/// `map[key]`, unless it is missing or null.
fn take(map: &mut Map<String, Value>, key: &'static str) -> Result<Value, StepError> {
    match map.remove(key) {
        None | Some(Value::Null) => Err(StepError::Missing(key)),
        Some(v) => Ok(v),
    }
}

fn v0_to_v1(event: Value) -> Result<Value, StepError> {
    let Value::Object(mut map) = event else {
        // Not an event at all: decoding names what is wrong with it.
        return Ok(event);
    };
    let mut out = Map::new();
    for key in ["session", "seq"] {
        if let Some(v) = map.remove(key) {
            out.insert(key.into(), v);
        }
    }
    out.insert("at".into(), take(&mut map, "ts")?);
    for key in ["turn", "step"] {
        if let Some(v) = map.remove(key) {
            out.insert(key.into(), v);
        }
    }
    let kind = match take(&mut map, "kind")? {
        Value::String(k) if !k.is_empty() => k,
        _ => return Err(StepError::Missing("kind")),
    };
    let kind = match kind.as_str() {
        "assistant" | "user" | "system" | "title" | "attempt" | "question" | "answer"
        | "artifact" | "compacted" | "forked" => kind,
        other => other.replacen('_', ".", 1),
    };
    out.insert("type".into(), Value::String(kind.clone()));
    match kind.as_str() {
        "user" => {
            let text = take(&mut map, "text")?;
            out.insert("content".into(), json!([{ "type": "text", "text": text }]));
        }
        "assistant" => {
            let text = take(&mut map, "text")?;
            out.insert("content".into(), json!([{ "type": "text", "text": text }]));
            out.insert("stop".into(), take(&mut map, "stop")?);
            // Version 0 kept no stream; v1's empty list says so.
            out.insert("stream".into(), json!([]));
        }
        _ => {}
    }
    out.extend(map);
    Ok(Value::Object(out))
}
