// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A recorded session turned back into what the person and the model did:
//! the script a re-run drives.

use harness_core::*;
use harness_host::rerun::{derive, first_difference, normalise, DeriveError, Step};

/// `events` with every `session.start` naming the built-in `id` at the
/// version the harness ships.
fn on_builtin(mut events: Vec<SessionEvent>, id: &str) -> Vec<SessionEvent> {
    let (_, parsed) = harness_preset::builtin(id).expect("a built-in");
    let version = parsed.preset.expect("it parses").reference.version;
    for e in &mut events {
        if let Event::SessionStart(s) = &mut e.event {
            s.preset = PresetRef {
                id: PresetId::from(id),
                version,
            };
        }
    }
    events
}

fn count(events: &[SessionEvent], name: &str) -> usize {
    events
        .iter()
        .filter(|e| e.event.type_name() == name)
        .count()
}

// T-EVL-07-1
#[test]
fn derive_script_from_tool_heavy() {
    let logged = harness_testkit::fixtures::tool_heavy().events;
    // As committed it names a preset version the harness no longer ships.
    let first = logged[0].session.clone();
    assert_eq!(
        derive(&logged).unwrap_err(),
        DeriveError::NoPresetText(first)
    );
    let events = on_builtin(logged, "chat");
    let script = derive(&events).expect("a script");
    // One reply per model request: each step's, and one more for every
    // attempt the loop retried.
    let requests = count(&events, "step.start") + count(&events, "attempt");
    assert_eq!(script.replies.len(), requests);
    assert!(script.replies.iter().all(|(lane, _)| lane == "reply"));
    assert_eq!(script.results.len(), count(&events, "tool.result"));
    let first_text = events.iter().find_map(|e| match &e.event {
        Event::User(u) => Some(u.content.clone()),
        _ => None,
    });
    let sent = script.steps.iter().find_map(|s| match s {
        Step::Send { content, .. } => Some(content.clone()),
        _ => None,
    });
    assert_eq!(sent, first_text);
    assert_eq!(script.steps[0], Step::Clock(events[0].at));
    assert!(matches!(script.steps[1], Step::Create { .. }));
    let names: Vec<&str> = script.specs.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "search_notes",
            "read_note",
            "fetch_quote",
            "artifact_create",
            "artifact_update"
        ]
    );
    // The first request failed and was retried: its reply is that error.
    let (_, busy) = &script.replies[0];
    assert!(matches!(&busy[..], [Err(e)] if e.code == "model.busy" && e.transient));
    // The three parallel calls' results are kept in call order, not in the
    // order they came back.
    let tools: Vec<&str> = script.results.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(&tools[..3], ["search_notes", "search_notes", "fetch_quote"]);
    assert_eq!(script.results[2].1.outcome, ToolOutcome::Error);
}

// T-EVL-07-3
#[test]
fn derive_rejects_result_before_call() {
    let logged = harness_testkit::fixtures::tool_heavy().events;
    let mut events = on_builtin(logged, "chat");
    let call = events
        .iter()
        .position(|e| matches!(&e.event, Event::ToolCall(c) if c.call.as_str() == "cal_0001"))
        .expect("the call");
    let result = events
        .iter()
        .position(|e| matches!(&e.event, Event::ToolResult(r) if r.call.as_str() == "cal_0001"))
        .expect("its result");
    let moved = events.remove(result);
    events.insert(call, moved);
    // The header is line 1, so the event at index `call` is on line `call + 2`.
    assert_eq!(
        derive(&events).unwrap_err(),
        DeriveError::Order {
            line: call + 2,
            what: "result before call".into()
        }
    );
}

#[test]
fn normalised_logs_differ_only_where_the_run_did() {
    let events = harness_testkit::fixtures::tool_heavy().events;
    let mut moved = events.clone();
    for e in &mut moved {
        e.at += 5_000;
        e.session = SessionId::from("ses_other");
        if let Some(t) = &mut e.turn {
            *t = TurnId::from(format!("{t}x").as_str());
        }
    }
    let (a, b) = (normalise(&events), normalise(&moved));
    assert_eq!(a.len(), events.len());
    assert!(a[0].contains("<ses:1>") && !a[0].contains("\"at\""));
    assert_eq!(first_difference(&a, &b), None);
    let mut short = b.clone();
    short.pop();
    let last = a.len() - 1;
    assert_eq!(
        first_difference(&a, &short),
        Some((last, a[last].clone(), String::new()))
    );
}
