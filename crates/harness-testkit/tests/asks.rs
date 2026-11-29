// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The asks fixture: the committed file, what "Ask widgets: spec v1"
//! section 9.1 lists, and every ask call against the validator and its
//! answer schema.

use harness_core::ask::{ask_spec, validate, validate_answer};
use harness_core::*;
use harness_testkit::fixtures;
use std::collections::BTreeMap;

const COMMITTED: &str = include_str!("../../../fixtures/asks.jsonl");
const LISTED: [&str; 4] = ["ask_form", "ask_decisions", "ask_time_slot", "ask_period"];
const IN_WORDS: &str = "Ask in words instead.";

struct Asked {
    turn: Option<TurnId>,
    call: ToolCall,
    result: ToolResult,
}

fn events() -> Vec<SessionEvent> {
    fixtures::asks().events
}

/// Every call with its result, in call order.
fn calls(events: &[SessionEvent]) -> Vec<Asked> {
    let mut results = BTreeMap::new();
    for e in events {
        if let Event::ToolResult(r) = &e.event {
            results.insert(r.call.clone(), r.clone());
        }
    }
    let calls = events.iter().filter_map(|e| match &e.event {
        Event::ToolCall(c) => Some(Asked {
            turn: e.turn.clone(),
            call: c.clone(),
            result: results.remove(&c.call).expect("every call has a result"),
        }),
        _ => None,
    });
    calls.collect()
}

fn text_of(r: &ToolResult) -> String {
    let texts = r.content.iter().filter_map(|b| match b {
        Block::Text { text } => Some(text.as_str()),
        _ => None,
    });
    texts.collect()
}

fn code(r: &ToolResult) -> Option<&str> {
    r.error.as_ref().map(|e| e.code.as_str())
}

fn answer(r: &ToolResult) -> Option<serde_json::Value> {
    serde_json::from_str(&text_of(r)).ok()
}

#[test]
fn the_committed_file_matches_the_generator() {
    let fixture = fixtures::by_name("asks").expect("known fixture");
    assert!(fixture.committed);
    assert!(COMMITTED == fixture.jsonl(), "run `cargo xtask fixtures`");
    assert_eq!(fixture.sessions(), 1);
}

#[test]
fn ask_user_is_asked_four_ways() {
    let events = events();
    let mut shapes = Vec::new();
    for e in &events {
        let Event::Question(q) = &e.event else {
            continue;
        };
        let a = events.iter().find_map(|e| match &e.event {
            Event::Answer(a) if a.question == q.question => Some(a.clone()),
            _ => None,
        });
        let a = a.expect("every question is answered or skipped");
        assert_eq!(a.by.scope, DeciderScope::App, "a person answered");
        let shape = match (a.skipped, q.options.is_empty(), q.multiple) {
            (true, _, _) => "skipped",
            (false, true, _) => "text only",
            (false, false, true) => "multiple pick",
            (false, false, false) => "single pick",
        };
        match shape {
            "multiple pick" => assert!(a.selected.len() > 1),
            "single pick" => assert_eq!(a.selected.len(), 1),
            "text only" => assert!(a.text.is_some() && a.selected.is_empty()),
            _ => assert!(a.selected.is_empty() && a.text.is_none()),
        }
        shapes.push(shape);
    }
    assert_eq!(
        shapes,
        ["single pick", "multiple pick", "text only", "skipped"]
    );
    for asked in calls(&events).iter().filter(|a| a.call.tool == "ask_user") {
        assert_eq!(asked.call.kind, ToolKind::Engine);
        assert_eq!(asked.result.outcome, ToolOutcome::Ok);
    }
}

#[test]
fn each_listed_ask_widget_is_called_and_answered() {
    let calls = calls(&events());
    for name in LISTED {
        let answered = calls.iter().any(|a| {
            a.call.tool == name
                && a.result.outcome == ToolOutcome::Ok
                && answer(&a.result).is_some_and(|v| v["answered"] == true)
        });
        assert!(answered, "{name} is never answered");
    }
    for a in calls.iter().filter(|a| ask_spec(&a.call.tool).is_some()) {
        assert_eq!(a.call.kind, ToolKind::Client, "{}", a.call.tool);
        assert!(a.call.effects.is_empty());
        assert_eq!(a.call.batch, None, "asks are serial");
        assert_eq!(a.result.display, None);
    }
}

/// What the loop does with each ask call's input: the first failure for a
/// tool in a turn reads as the validator's reason, the second as "Ask in
/// words instead.", and only a valid call reaches the app.
#[test]
fn every_ask_call_reads_as_the_validator_says() {
    let mut failed: Vec<(Option<TurnId>, String)> = Vec::new();
    let (mut retried, mut in_words) = (0, 0);
    let calls = calls(&events());
    for (i, a) in calls.iter().enumerate() {
        if ask_spec(&a.call.tool).is_none() {
            continue;
        }
        let key = (a.turn.clone(), a.call.tool.clone());
        match validate(&a.call.tool, &a.call.input) {
            Ok(()) => assert_ne!(code(&a.result), Some("ask.invalid")),
            Err(e) => {
                assert_eq!(a.result.outcome, ToolOutcome::Error);
                assert_eq!(code(&a.result), Some("ask.invalid"));
                assert_eq!(a.result.duration_ms, None, "it never ran");
                if failed.contains(&key) {
                    assert_eq!(text_of(&a.result), IN_WORDS);
                    in_words += 1;
                } else {
                    assert_eq!(text_of(&a.result), e.reason);
                    failed.push(key.clone());
                    // Retried: the next call in the turn is the same tool,
                    // valid.
                    let next = calls.get(i + 1).filter(|n| n.turn == a.turn);
                    let fixed = next.is_some_and(|n| {
                        n.call.tool == a.call.tool && validate(&n.call.tool, &n.call.input).is_ok()
                    });
                    retried += usize::from(fixed);
                }
            }
        }
    }
    assert_eq!(retried, 1, "one malformed ask_form is retried");
    assert_eq!(in_words, 1, "one falls back to words");
}

#[test]
fn every_answer_matches_its_answer_schema() {
    let (mut skipped, mut moved_on, mut unreadable) = (0, 0, 0);
    for a in calls(&events()) {
        let Some(spec) = ask_spec(&a.call.tool) else {
            continue;
        };
        if code(&a.result) == Some("ask.unreadable") {
            assert_eq!(a.result.outcome, ToolOutcome::Error);
            unreadable += 1;
        }
        if a.result.outcome != ToolOutcome::Ok {
            continue;
        }
        let v = answer(&a.result).expect("an answer is one JSON text block");
        assert_eq!(a.result.content.len(), 1);
        let read: Value = serde_json::from_str(&text_of(&a.result)).unwrap();
        assert_eq!(validate_answer(spec.name, &read), Ok(()), "{}", a.call.call);
        skipped += usize::from(v["reason"] == "skipped");
        moved_on += usize::from(v["reason"] == "moved_on");
        assert!(a.result.duration_ms.is_some(), "the app answered");
    }
    assert_eq!((skipped, moved_on, unreadable), (1, 1, 1));
}

#[test]
fn one_ask_outlives_a_disconnect_and_one_times_out() {
    let events = events();
    let (mut kept, mut timed_out) = (0, 0);
    for (i, e) in events.iter().enumerate() {
        let Event::SessionStatus(st) = &e.event else {
            continue;
        };
        if st.status != Status::AwaitingClient {
            continue;
        }
        assert_eq!(e.step, None);
        assert_eq!(st.deadline, Some(e.at + 600_000), "chat waits ten minutes");
        assert_eq!(st.calls.len(), 1);
        let open = events[..i].iter().any(|p| {
            matches!(&p.event, Event::ToolCall(c) if c.call == st.calls[0] && ask_spec(&c.tool).is_some())
        });
        assert!(open, "the open call is an ask");
        let after = &events[i + 1..];
        let (at, result) = after
            .iter()
            .find_map(|n| match &n.event {
                Event::ToolResult(r) if r.call == st.calls[0] => Some((n.at, r.clone())),
                _ => None,
            })
            .expect("the call ends");
        let back = after.iter().find_map(|n| match &n.event {
            Event::SessionStatus(s) if s.status == Status::Active => Some(n.at),
            _ => None,
        });
        let back = back.expect("the app comes back");
        match result.outcome {
            ToolOutcome::Ok => {
                assert!(
                    back < at && at < e.at + 600_000,
                    "answered after it is back"
                );
                assert!(answer(&result).is_some_and(|v| v["answered"] == true));
                // The duration runs from the call, across the time away.
                let called = events[..i].iter().rev().find_map(|p| match &p.event {
                    Event::ToolCall(c) if c.call == st.calls[0] => Some(p.at),
                    _ => None,
                });
                assert_eq!(result.duration_ms, Some(at - called.unwrap()));
                kept += 1;
            }
            ToolOutcome::Timeout => {
                assert!(at > e.at + 600_000 && back > at);
                assert_eq!(code(&result), Some("client.gone"));
                assert!(
                    text_of(&result).contains("did not run: the app that runs it is not connected")
                );
                timed_out += 1;
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!((kept, timed_out), (1, 1));
}

#[test]
fn the_asks_are_offered_once_as_the_specs_give_them() {
    let events = events();
    let offered: Vec<Vec<ToolSpec>> = events
        .iter()
        .filter_map(|e| match &e.event {
            Event::StepStart(s) => s.tools.clone(),
            _ => None,
        })
        .collect();
    assert_eq!(offered.len(), 1, "tools are recorded when they change");
    let names: Vec<&str> = offered[0].iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names[0], "ask_user");
    assert_eq!(names[1..], LISTED);
    for t in &offered[0][1..] {
        let spec = ask_spec(&t.name).unwrap();
        assert_eq!(t, &ask::ask_tool_spec(spec));
    }
}
