// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Stopping helpers (AGT-09): with their parent, or one by one by the
//! parent's app or the shell.

mod common_agents;

use common_agents::*;
use harness_core::*;
use harness_host::{AppKind, HostError, Reply};
use harness_log::{ModelEvent, ModelStop};

fn delegate(task: &str) -> String {
    let input = Value::object([("task", Value::from(task)), ("title", Value::from("Read"))]);
    serde_json::to_string(&input).unwrap()
}

/// A parent whose one helper is held open in its second step, having said
/// "Read 1 of 3 files." in its first; the parent and the call.
fn running(b: &Bench) -> (SessionId, CallId) {
    let s = b.create();
    b.m.model
        .calls(&[("delegate_task", &delegate("Read the three files"))]);
    b.m.model.push_on(
        CHILD,
        Reply::Events(vec![
            Ok(ModelEvent::Text("Read 1 of 3 files.".into())),
            Ok(ModelEvent::ToolCall {
                tool: "read_file".into(),
                input: r#"{"path":"Design/a.md"}"#.into(),
            }),
            Ok(harness_host::scripted::done(ModelStop::ToolUse)),
        ]),
    );
    b.child_hangs();
    b.send(&s, "Have a helper read the files.");
    let call = b.m.log(&s).into_iter().find_map(|e| match e.event {
        Event::ToolCall(c) if c.tool == "delegate_task" => Some(c.call),
        _ => None,
    });
    (s, call.expect("the delegate call"))
}

fn turn_end(log: &[SessionEvent]) -> Option<(SessionEvent, TurnEnd)> {
    log.iter().find_map(|e| match &e.event {
        Event::TurnEnd(t) => Some((e.clone(), t.clone())),
        _ => None,
    })
}

// T-AGT-09-1
#[test]
fn cancelling_the_parent_cancels_the_child_first() {
    let b = bench(&[("a.md", "A.\n")], "");
    let (s, _) = running(&b);
    let child = b.children().pop().expect("a helper");
    b.m.block_on(b.m.host.cancel(&b.app, &s)).unwrap();
    b.m.run();
    let (child_end, t) = turn_end(&b.m.log(&child)).expect("the helper's turn end");
    assert_eq!(t.stop, TurnStop::Cancelled);
    let log = b.m.log(&s);
    let result = log.iter().find(|e| matches!(e.event, Event::ToolResult(_)));
    let result = result.expect("the call's result");
    assert!(child_end.at <= result.at);
    let Event::ToolResult(r) = &result.event else {
        unreachable!()
    };
    assert_eq!(r.outcome, ToolOutcome::Cancelled);
    let (_, t) = turn_end(&log).expect("the parent's turn end");
    assert_eq!(t.stop, TurnStop::Cancelled);
}

// T-AGT-09-2
#[test]
fn stop_child_ends_the_call_and_the_parent_goes_on() {
    let b = bench(&[("a.md", "A.\n")], "");
    let (s, call) = running(&b);
    b.m.model.text("I will finish it myself.");
    b.m.block_on(b.m.host.stop_child(&b.app, &s, &call))
        .unwrap();
    b.m.run();
    let r = b.results(&s).pop().expect("the call's result");
    assert_eq!(
        r.error.as_ref().map(|e| e.code.as_str()),
        Some("delegate.stopped")
    );
    let got = text(&r);
    assert!(got.starts_with("The helper was stopped."), "{got}");
    assert!(got.ends_with("Read 1 of 3 files."), "{got}");
    let (_, t) = turn_end(&b.m.log(&s)).expect("the parent's turn end");
    assert_eq!(t.stop, TurnStop::Done);
    let said = b.m.log(&s).into_iter().rev().find_map(|e| match e.event {
        Event::Assistant(a) => Some(a.content),
        _ => None,
    });
    assert_eq!(said, Some(vec![Block::text("I will finish it myself.")]));
}

// T-AGT-09-3
#[test]
fn only_the_owner_or_the_shell_may_stop_a_child() {
    let b = bench(&[("a.md", "A.\n")], "");
    let (s, call) = running(&b);
    let child = b.children().pop().expect("a helper");
    let other = b.m.caller(&b.m.app_token("other", AppKind::FirstParty));
    let stopped = b.m.block_on(b.m.host.stop_child(&other, &s, &call));
    // Another app's session is not found, as for every other call.
    assert_eq!(stopped, Err(HostError::NotFound));
    b.m.run();
    assert!(turn_end(&b.m.log(&child)).is_none());
    b.m.block_on(b.m.host.stop_child(&b.shell, &s, &call))
        .unwrap();
    b.m.run();
    assert!(turn_end(&b.m.log(&child)).is_some());
}
