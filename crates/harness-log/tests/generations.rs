// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Generations as committed: revision 1 logs decode and rebuild every
//! request well formed, and a cut line is an error that names it.

use harness_core::*;
use harness_log::*;
use std::collections::BTreeMap;

/// Logs written at schema revision 1, with their event counts.
const REVISION_ONE: &[(&str, &str, usize)] = &[
    (
        "chat-basic",
        include_str!("../../../fixtures/chat-basic.jsonl"),
        64,
    ),
    (
        "tool-heavy",
        include_str!("../../../fixtures/tool-heavy.jsonl"),
        37,
    ),
    (
        "approval",
        include_str!("../../../fixtures/approval.jsonl"),
        63,
    ),
];

/// Every request of every session of a log, with its step.
fn requests(events: &[SessionEvent]) -> Vec<(StepId, ModelRequest)> {
    let mut own: BTreeMap<SessionId, Vec<SessionEvent>> = BTreeMap::new();
    for e in events {
        own.entry(e.session.clone()).or_default().push(e.clone());
    }
    let mut out = Vec::new();
    for (id, log) in &own {
        let parent = log.iter().find_map(|e| match &e.event {
            Event::Forked(f) => Some(f.from.clone()),
            _ => None,
        });
        let full = match parent {
            Some(p) => resolve_fork(&own[&p], log).expect("the fork point is in the parent"),
            None => log.clone(),
        };
        for e in full.iter().filter(|e| &e.session == id) {
            if let (Event::StepStart(_), Some(step)) = (&e.event, &e.step) {
                let request = request_for(&full, step).expect("the request rebuilds");
                out.push((step.clone(), request));
            }
        }
    }
    out
}

// T-EVL-05-3
#[test]
fn revision_one_fixtures_still_decode() {
    for (name, text, count) in REVISION_ONE {
        let header: LogHeader = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!(header.revision, 1, "{name}");
        let g = decode(text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(g.written_version, 1, "{name}");
        assert_eq!(g.events.len(), *count, "{name}");
        let requests = requests(&g.events);
        assert!(!requests.is_empty(), "{name}");
        for (step, request) in &requests {
            let violations = check_request(request, false);
            assert!(violations.is_empty(), "{name} {step}: {violations:?}");
        }
    }
}

// T-EVL-05-4
#[test]
fn truncated_fixture_line_is_a_decode_error() {
    let text = REVISION_ONE[0].1;
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 65);
    let mut cut = lines[..64].join("\n");
    cut.push('\n');
    cut.push_str(&lines[64][..20]);
    let err = decode(&cut).expect_err("a cut line does not decode");
    let line = match &err {
        LogError::Line { line, .. } | LogError::Field { line, .. } => *line,
        other => panic!("{other:?}"),
    };
    assert_eq!(line, 65);
    assert!(err.to_string().starts_with("line 65: "), "{err}");
}
