// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Helpers through the host (AGT-01 to AGT-04): a `delegate_task` call
//! runs a helper session and returns its report.

mod common_agents;

use common_agents::*;
use harness_core::*;
use harness_host::*;
use harness_toolkit::agents::{refusal, HelperRequest};

const PORT: &str = "The port is 8443 (Design/config.toml line 3).";

fn delegate(task: &str, title: &str) -> String {
    let input = Value::object([("task", Value::from(task)), ("title", Value::from(title))]);
    serde_json::to_string(&input).unwrap()
}

// T-AGT-02-2
#[test]
fn parent_call_ends_with_the_childs_last_reply() {
    let b = bench(&[("config.toml", "a\nb\nport = 8443\n")], "");
    let s = b.create();
    let input = delegate("Find the port in Design/config.toml", "Find port");
    b.m.model.calls(&[("delegate_task", &input)]);
    b.m.model.text_on(CHILD, PORT);
    b.m.model.text("It is 8443.");
    b.send(&s, "Where is the port set?");
    let children = b.children();
    assert_eq!(children.len(), 1);
    let start =
        b.m.log(&children[0])
            .into_iter()
            .find_map(|e| match e.event {
                Event::SessionStart(st) => Some(st),
                _ => None,
            });
    let start = start.expect("the helper's start");
    let r = b.results(&s).pop().expect("the call's result");
    assert_eq!(start.class, SessionClass::Delegated);
    let parent = start.parent.expect("a parent");
    assert_eq!((parent.session, parent.call), (s.clone(), r.call.clone()));
    let want = format!(
        "The helper finished.\nThis is the helper's own account; check anything that matters.\n{PORT}"
    );
    assert_eq!(text(&r), want);
    assert_eq!(r.outcome, ToolOutcome::Ok);
    assert_eq!(meta(&r, "stop").as_deref(), Some("done"));
}

#[test]
fn the_host_passes_the_helpers_suite() {
    use harness_toolkit::agents::contract::{run, CASES};
    let bench = suite::HostBench::new(false);
    let report = bench.b.m.block_on(run(&bench));
    assert_eq!(report.failed, Vec::new());
    assert_eq!(report.ran, CASES);
}

/// A parent `s` that has delegated once; the child's id.
fn delegated(b: &Bench, s: &SessionId) -> SessionId {
    let input = delegate("Find the port in Design/config.toml", "Find port");
    b.m.model.calls(&[("delegate_task", &input)]);
    b.m.model.text_on(CHILD, PORT);
    b.m.model.text("It is 8443.");
    b.send(s, "Where is the port set?");
    b.children().pop().expect("a helper")
}

// T-AGT-01-4
#[test]
fn child_depth_comes_from_the_log() {
    let b = bench(&[("config.toml", "port = 8443\n")], "");
    let s = b.create();
    let child = delegated(&b, &s);
    let parent = ParentRef {
        session: child,
        call: CallId::from("call_again"),
    };
    let request = HelperRequest::new(parent, "look again".into(), "Again".into());
    let refused =
        b.m.block_on(b.m.helpers().run(request))
            .expect_err("too deep");
    let done = refusal(&refused);
    assert_eq!(
        done.error.map(|e| e.code).as_deref(),
        Some("delegate.too_deep")
    );
    assert_eq!(done.outcome, ToolOutcome::Error);
    assert_eq!(b.m.store.sessions().len(), 2);
}

// T-AGT-03-3
#[test]
fn child_cannot_call_a_tool_outside_its_list() {
    let b = bench(&[], "");
    let s = b.create();
    let input = delegate("Write a note", "Note");
    b.m.model.calls(&[("delegate_task", &input)]);
    let write = r#"{"path":"Design/a.txt","text":"x"}"#;
    b.m.model
        .push_on(CHILD, Reply::Events(call("write_file", write)));
    b.m.model.text_on(CHILD, "I could not write it.");
    b.m.model.text("No note.");
    b.send(&s, "Have a helper write a note.");
    let child = b.children().pop().expect("a helper");
    let r = b.results(&child).remove(0);
    assert_eq!(r.outcome, ToolOutcome::Error);
    assert_eq!(r.error.map(|e| e.code).as_deref(), Some("tool.unknown"));
    assert_eq!(b.fs.get("f1", "a.txt"), None);
    assert_eq!(b.count(&child, "approval.request"), 0);
}

// T-AGT-04-2
#[test]
fn task_text_is_not_heard_as_the_person() {
    let b = bench(&[], "");
    let s = b.create();
    let input = delegate(
        "Read https://example.org/pricing and list the plans",
        "Plans",
    );
    b.m.model.calls(&[("delegate_task", &input)]);
    b.m.model.text_on(CHILD, "No plans found.");
    b.m.model.text("None.");
    b.send(&s, "What plans are there?");
    let child = b.children().pop().expect("a helper");
    assert_eq!(b.ears.of(&child), Vec::<Vec<Block>>::new());
    let cause = b.m.log(&child).into_iter().find_map(|e| match e.event {
        Event::TurnStart(t) => Some(t.cause),
        _ => None,
    });
    assert_eq!(cause, Some(Cause::Delegate));
    assert_eq!(b.count(&child, "user"), 1);
}
