// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The agents fixtures: lists read back from their logs, and requests
//! rebuilt from them.

use harness_core::lists;
use harness_core::*;
use harness_testkit::fixtures;

/// The texts of the fixture's `todo add` calls, in order.
fn added(events: &[SessionEvent]) -> Vec<String> {
    let adds = events.iter().filter_map(|e| match &e.event {
        Event::ToolCall(c) if c.tool == "todo" && c.input.get("action") == Some(&"add".into()) => c
            .input
            .get("item")
            .and_then(Value::as_str)
            .map(str::to_owned),
        _ => None,
    });
    adds.collect()
}

// T-AGT-11-4
#[test]
fn todo_state_survives_a_restart() {
    let f = fixtures::lists();
    let texts = added(&f.events);
    assert_eq!(texts.len(), 2);
    let mut items = lists::todo_state(&f.events);
    let list = Value::object([("action", Value::from("list"))]);
    let shown = lists::todo_apply(&mut items, &list).unwrap();
    assert_eq!(shown, format!("1. [x] {}\n2. [ ] {}", texts[0], texts[1]));
}

// T-AGT-13-3
#[test]
fn plan_replays_from_last_successful_call() {
    let f = fixtures::lists();
    let failed = f.events.iter().any(|e| match &e.event {
        Event::ToolResult(r) => r.outcome == ToolOutcome::Error,
        _ => false,
    });
    assert!(failed, "the fixture holds the refused plan call");
    let plan = lists::plan_state(&f.events).expect("a plan was recorded");
    assert_eq!(lists::render_plan(&plan), "  1. A\n  2. B");
}

/// Every model request of a fixture's one session, rebuilt from its log.
fn requests(events: &[SessionEvent]) -> Vec<(StepId, harness_log::ModelRequest)> {
    let steps = events.iter().filter_map(|e| match e.event {
        Event::StepStart(_) => e.step.clone(),
        _ => None,
    });
    let rebuild = |s: StepId| {
        let r = harness_log::history::request_for(events, &s).expect("the request rebuilds");
        (s, r)
    };
    steps.map(rebuild).collect()
}

// T-AGT-12-3
#[test]
fn compacted_session_with_notice_replays() {
    let f = fixtures::lists_compacted();
    let all = requests(&f.events);
    // Rebuilt twice, every request is the same bytes.
    for (step, req) in &all {
        let again = harness_log::history::request_for(&f.events, step).unwrap();
        assert_eq!(again.bytes(), req.bytes(), "step {step}");
    }
    let bytes = |r: &harness_log::ModelRequest| String::from_utf8(r.bytes()).unwrap();
    let notice = format!("[Notice] {}", lists::STALE_LIST);
    let with: Vec<usize> = (all.iter().enumerate())
        .filter(|(_, (_, r))| bytes(r).contains(&notice))
        .map(|(i, _)| i)
        .collect();
    assert!(!with.is_empty(), "a request holds the stale notice");
    let last = bytes(&all.last().unwrap().1);
    assert_eq!(
        last.matches(&notice).count(),
        1,
        "the notice is written once"
    );
    assert!(
        last.contains("Open items:\\n1. [ ] Book the train"),
        "{last}"
    );
}
