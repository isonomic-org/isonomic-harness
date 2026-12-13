// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Two logs side by side: without the times and ids a run cannot
//! reproduce, a re-run and its log are the same lines.

use harness_core::SessionEvent;
use serde_json::Value;
use std::collections::BTreeMap;

/// The id fields replaced, by key, with the placeholder's kind.
const IDS: &[(&str, &str)] = &[
    ("session", "ses"),
    ("from", "ses"),
    ("parent", "ses"),
    ("child", "ses"),
    ("turn", "turn"),
    ("after_turn", "turn"),
    ("step", "step"),
    ("call", "call"),
    ("calls", "call"),
    ("approval", "apr"),
];

/// Fields removed wherever they are: times a run does not reproduce.
const TIMES: &[&str] = &["at", "duration_ms"];

/// One line per event: its JSON with `at` and `duration_ms` removed, the
/// time of each stream chunk (its third number, milliseconds into the
/// step) dropped, and every session, turn, step, call and approval id
/// replaced by `<ses:n>`, `<turn:n>`, `<step:n>`, `<call:n>`, `<apr:n>`,
/// n counting first appearances from 1.
pub fn normalise(events: &[SessionEvent]) -> Vec<String> {
    let mut seen: BTreeMap<(&'static str, String), usize> = BTreeMap::new();
    events
        .iter()
        .map(|e| {
            let mut v = serde_json::to_value(e).unwrap_or(Value::Null);
            walk(&mut v, &mut seen);
            v.to_string()
        })
        .collect()
}

fn walk(v: &mut Value, seen: &mut BTreeMap<(&'static str, String), usize>) {
    match v {
        Value::Object(map) => {
            for t in TIMES {
                map.remove(*t);
            }
            if let Some(Value::Array(chunks)) = map.get_mut("stream") {
                for c in chunks.iter_mut() {
                    if let Value::Array(parts) = c {
                        parts.truncate(2);
                    }
                }
            }
            for (key, value) in map.iter_mut() {
                match IDS.iter().find(|(k, _)| k == key) {
                    Some((_, kind)) => replace(value, kind, seen),
                    None => walk(value, seen),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|i| walk(i, seen)),
        _ => {}
    }
}

fn replace(v: &mut Value, kind: &'static str, seen: &mut BTreeMap<(&'static str, String), usize>) {
    match v {
        Value::String(id) => {
            let next = seen.iter().filter(|((k, _), _)| *k == kind).count() + 1;
            let n = *seen.entry((kind, id.clone())).or_insert(next);
            *id = format!("<{kind}:{n}>");
        }
        Value::Array(items) => items.iter_mut().for_each(|i| replace(i, kind, seen)),
        other => walk(other, seen),
    }
}

/// The first index where two normalised logs differ, with both lines
/// (an absent line is the empty string); `None` when they are equal.
pub fn first_difference(a: &[String], b: &[String]) -> Option<(usize, String, String)> {
    let line = |l: &[String], n: usize| l.get(n).cloned().unwrap_or_default();
    (0..a.len().max(b.len()))
        .find(|&n| a.get(n) != b.get(n))
        .map(|n| (n, line(a, n), line(b, n)))
}
