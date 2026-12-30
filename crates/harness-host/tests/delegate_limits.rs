// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A helper's limits (AGT-06, AGT-07): a grace step at its step limit,
//! and how many helpers run at once and in one turn.

mod common_agents;

use common_agents::suite::script;
use common_agents::*;
use harness_core::*;
use harness_toolkit::agents::contract::ChildScript;

fn delegate(task: &str) -> String {
    let input = Value::object([("task", Value::from(task)), ("title", Value::from("Look"))]);
    serde_json::to_string(&input).unwrap()
}

// T-AGT-06-4
#[test]
fn child_at_step_limit_reports_in_a_grace_step() {
    let b = bench(&[("a.md", "Nothing.\n")], "steps = 2");
    let s = b.create();
    let last = "Found nothing yet in Design/a.md.";
    b.m.model
        .calls(&[("delegate_task", &delegate("Find the port"))]);
    script(&b.m, CHILD, &ChildScript::Loop { reply: last.into() });
    b.m.model.text("Nothing found.");
    b.send(&s, "Have a helper find the port.");
    let seen: Vec<_> =
        b.m.model
            .seen()
            .into_iter()
            .filter(|r| r.lane == CHILD)
            .collect();
    assert_eq!(seen.len(), 3);
    assert!(seen[2].request.tools.is_empty());
    assert!(!seen[1].request.tools.is_empty());
    let r = b.results(&s).pop().expect("the call's result");
    assert_eq!(
        r.error.as_ref().map(|e| e.code.as_str()),
        Some("delegate.failed")
    );
    assert_eq!(meta(&r, "stop").as_deref(), Some("steps"));
    let got = text(&r);
    assert!(got.starts_with("The helper ran out of room."), "{got}");
    assert!(got.ends_with(last), "{got}");
}

// T-AGT-07-2
#[test]
fn third_child_at_once_is_refused() {
    let b = bench(&[], "max_children = 2");
    let s = b.create();
    let input = [delegate("One"), delegate("Two"), delegate("Three")];
    let calls: Vec<_> = input
        .iter()
        .map(|i| ("delegate_task", i.as_str()))
        .collect();
    b.m.model.calls(&calls);
    for _ in 0..3 {
        b.child_hangs();
    }
    b.send(&s, "Look at three things at once.");
    assert_eq!(b.children().len(), 2);
    let results = b.results(&s);
    assert_eq!(results.len(), 1);
    let r = &results[0];
    assert_eq!(
        r.error.as_ref().map(|e| e.code.as_str()),
        Some("delegate.too_many")
    );
    let want = "Only 2 helper(s) can run at a time. Wait for it, or do this step yourself.";
    assert_eq!(text(r), want);
    b.m.block_on(b.m.host.cancel(&b.app, &s)).unwrap();
    b.m.run();
}

// T-AGT-07-3
#[test]
fn seventh_child_in_a_turn_is_refused() {
    let b = bench(&[], "max_children = 1\nmax_per_turn = 6");
    let s = b.create();
    for n in 0..7 {
        b.m.model
            .calls(&[("delegate_task", &delegate(&format!("Look {n}")))]);
        b.m.model.text_on(CHILD, "Done.");
    }
    b.m.model.text("All looked at.");
    b.send(&s, "Look at seven things, one by one.");
    let results = b.results(&s);
    assert_eq!(results.len(), 7);
    let r = &results[6];
    assert_eq!(
        r.error.as_ref().map(|e| e.code.as_str()),
        Some("delegate.limit")
    );
    assert_eq!(b.children().len(), 6);
    assert_eq!(b.m.store.sessions().len(), 7);
}
