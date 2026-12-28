// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Helper sessions as sessions (AGT-10): listed only when asked for,
//! closed to input, and sealed by a restart.

mod common_agents;

use common_agents::*;
use harness_core::*;
use harness_host::{ForkPoint, HostError, SessionFilter};

fn delegate(task: &str) -> String {
    let input = Value::object([("task", Value::from(task)), ("title", Value::from("Look"))]);
    serde_json::to_string(&input).unwrap()
}

/// A parent that has finished `n` delegations.
fn delegated(b: &Bench, n: usize) -> SessionId {
    let s = b.create();
    for k in 0..n {
        b.m.model
            .calls(&[("delegate_task", &delegate(&format!("Look {k}")))]);
        b.m.model.text_on(CHILD, "Done.");
    }
    b.m.model.text("All done.");
    b.send(&s, "Look at the things.");
    s
}

// T-AGT-10-1
#[test]
fn children_are_not_listed_by_default() {
    let b = bench(&[], "");
    let s = delegated(&b, 2);
    let list = |filter| {
        b.m.block_on(b.m.host.list_sessions(&b.app, filter))
            .unwrap()
    };
    let all = list(SessionFilter::default());
    assert_eq!(all.items.len(), 1);
    assert_eq!(all.items[0].id, s);
    let helpers = list(SessionFilter {
        class: Some(SessionClass::Delegated),
        ..SessionFilter::default()
    });
    assert_eq!(helpers.items.len(), 2);
    for h in &helpers.items {
        assert_eq!(h.parent.as_ref().map(|p| &p.session), Some(&s));
    }
}

// T-AGT-10-2
#[test]
fn a_child_takes_no_input_and_cannot_be_forked() {
    let b = bench(&[], "");
    delegated(&b, 1);
    let child = b.children().pop().expect("a helper");
    let before = b.m.log(&child);
    let turn = before.iter().find_map(|e| e.turn.clone()).expect("a turn");
    let h = &b.m.host;
    let sent = b.m.block_on(h.send(&b.app, &child, say("more")));
    assert_eq!(sent.map(|_| ()), Err(HostError::Unauthorized));
    let at = ForkPoint::AfterTurn(turn);
    let forked =
        b.m.block_on(h.fork_session(&b.app, &child, at, ForkReason::Branch));
    assert_eq!(forked.map(|_| ()), Err(HostError::Unauthorized));
    let renamed = b.m.block_on(h.rename_session(&b.app, &child, "x".into()));
    assert_eq!(renamed, Err(HostError::Unauthorized));
    b.m.run();
    assert_eq!(b.m.log(&child), before);
}

// T-AGT-10-3
#[test]
fn restart_seals_parent_call_and_child_turn() {
    let b = bench(&[], "");
    let s = b.create();
    b.m.model.calls(&[("delegate_task", &delegate("Look"))]);
    b.child_call("read_file", r#"{"path":"Design/a.md"}"#);
    b.child_hangs();
    b.send(&s, "Have a helper look.");
    let child = b.children().pop().expect("a helper");
    let again = bench_on(&[], "", Some(&b.m));
    assert_eq!(again.m.block_on(again.m.host.recover()), Ok(2));
    again.m.run();
    let stop = again.m.log(&child).into_iter().find_map(|e| match e.event {
        Event::TurnEnd(t) => Some(t.stop),
        _ => None,
    });
    assert_eq!(stop, Some(TurnStop::Interrupted));
    let results = again.results(&s);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].outcome, ToolOutcome::Cancelled);
}

// A helper is archived with its parent (AGT-10), and unarchived with it.
#[test]
fn children_are_archived_with_their_parent() {
    let b = bench(&[], "");
    let s = delegated(&b, 2);
    let archived = |on: bool| {
        let filter = SessionFilter {
            class: Some(SessionClass::Delegated),
            archived: Some(on),
            ..SessionFilter::default()
        };
        let page = b.m.block_on(b.m.host.list_sessions(&b.app, filter));
        page.unwrap().items.len()
    };
    assert_eq!(archived(true), 0);
    b.m.block_on(b.m.host.archive_session(&b.app, &s, true))
        .unwrap();
    assert_eq!(archived(true), 2);
    b.m.block_on(b.m.host.archive_session(&b.app, &s, false))
        .unwrap();
    assert_eq!(archived(false), 2);
}
