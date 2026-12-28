// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A summary keeps the open to-do items and the current plan step.

use harness_compact::with_open_items;
use harness_core::*;

fn calls(list: &[(&str, Value)]) -> Vec<SessionEvent> {
    let mut out = Vec::new();
    for (n, (tool, input)) in list.iter().enumerate() {
        let call = CallId::from(format!("cal_{n:04}").as_str());
        let ev = |seq: usize, event| SessionEvent {
            session: SessionId::from("ses_a"),
            seq: seq as u64,
            at: 0,
            turn: None,
            step: None,
            event,
        };
        out.push(ev(
            2 * n + 1,
            Event::ToolCall(ToolCall {
                call: call.clone(),
                tool: (*tool).into(),
                kind: ToolKind::Engine,
                input: input.clone(),
                input_raw: None,
                effects: vec![],
                batch: None,
                child: None,
            }),
        ));
        out.push(ev(
            2 * n + 2,
            Event::ToolResult(ToolResult {
                meta: None,
                call,
                outcome: ToolOutcome::Ok,
                content: vec![],
                error: None,
                truncated: None,
                duration_ms: None,
                display: None,
            }),
        ));
    }
    out
}

fn todo(action: &str, item: &str) -> (&'static str, Value) {
    let input = Value::object([("action", Value::from(action)), ("item", Value::from(item))]);
    ("todo", input)
}

// T-AGT-12-1
#[test]
fn summary_ends_with_open_items() {
    let steps = Value::Array(["Read", "Write", "Check"].map(Value::from).to_vec());
    let plan = Value::object([("steps", steps), ("current", Value::from(2u64))]);
    let events = calls(&[
        todo("add", "Read the brief"),
        todo("add", "Draft the outline"),
        todo("add", "Send for review"),
        todo("done", "1"),
        todo("start", "2"),
        ("plan", plan),
    ]);
    let block =
        "Open items:\n2. [>] Draft the outline\n3. [ ] Send for review\nPlan step 2 of 3: Write";
    let kept = with_open_items("The person wants a report.", &events, 1000);
    assert_eq!(kept, format!("The person wants a report.\n\n{block}"));
    // Nothing open, or no room on this profile: the summary as written.
    assert_eq!(
        with_open_items("S.", &events[..2], 1000),
        "S.\n\nOpen items:\n1. [ ] Read the brief"
    );
    assert_eq!(with_open_items("S.", &[], 1000), "S.");
    assert_eq!(with_open_items("S.", &events, 0), "S.");
    // A short limit cuts whole lines and says more are on the list.
    let cut = with_open_items("S.", &events, 60);
    assert!(cut.ends_with(harness_core::lists::MORE_ITEMS), "{cut}");
}
