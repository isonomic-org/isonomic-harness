// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `find_tool { use, input }`: the found tool runs as if called directly,
//! its failures name its fields, and the tool list never changes.

mod common;
use common::specs::*;
use common::*;
use harness_core::*;
use harness_loop::*;

fn session() -> Driver {
    let list = vec![read_file(), find_tool()];
    let mut cfg = Config::new(preset("test"), None, list);
    cfg.findable = vec![write_file(), trash_path()];
    Driver::with(cfg)
}

fn results(d: &Driver) -> Vec<ToolResult> {
    let all = d.own().into_iter().filter_map(|e| match &e.event {
        Event::ToolResult(r) => Some(r.clone()),
        _ => None,
    });
    all.collect()
}

fn calls(d: &Driver) -> Vec<ToolCall> {
    let all = d.own().into_iter().filter_map(|e| match &e.event {
        Event::ToolCall(c) => Some(c.clone()),
        _ => None,
    });
    all.collect()
}

fn tool_lists(d: &Driver) -> Vec<Vec<String>> {
    let all = d.own().into_iter().filter_map(|e| match &e.event {
        Event::StepStart(s) => s
            .tools
            .as_ref()
            .map(|l| l.iter().map(|t| t.name.clone()).collect()),
        _ => None,
    });
    all.collect()
}

// T-TLS-18-1
#[test]
fn forwarded_call_runs_the_found_tool() {
    let mut d = session();
    d.user("Write a note.");
    let input = r#"{"use":"write_file","input":"{\"path\":\"Design/n.md\",\"text\":\"hi\"}"}"#;
    d.call_tools(&[("find_tool", input)]);
    let logged = &calls(&d)[0];
    assert_eq!(logged.tool, "find_tool");
    assert_eq!(logged.effects, write_file().effects);
    // The person allows the write; the found tool runs.
    if let Some(a) = d.last_of(|e| match e {
        Event::ApprovalRequest(a) => Some(a.approval.clone()),
        _ => None,
    }) {
        d.send(Input::Decision(allow(a)));
    }
    let (run, spec) = d.runs.last().expect("it ran").clone();
    assert_eq!(
        (run.tool.as_str(), spec.name.as_str()),
        ("write_file", "write_file")
    );
    let want = Value::object([
        ("path", Value::from("Design/n.md")),
        ("text", Value::from("hi")),
    ]);
    assert_eq!(run.input, want);
    d.tool_ok(&run.call, "Wrote Design/n.md.");
    let r = &results(&d)[0];
    assert_eq!(r.outcome, ToolOutcome::Ok);
    let forwarded = r.meta.as_ref().and_then(|m| m.get("forwarded"));
    assert_eq!(forwarded, Some(&Value::from("write_file")));
}

fn allow(approval: ApprovalId) -> ApprovalDecision {
    ApprovalDecision {
        remember: None,
        approval,
        decision: Decision::Allow,
        basis: Basis::User,
        by: Decider {
            scope: DeciderScope::Shell,
            app: None,
        },
        answer: None,
        reason: None,
    }
}

fn first_text(r: &ToolResult) -> &str {
    match r.content.first() {
        Some(Block::Text { text }) => text,
        other => panic!("{other:?}"),
    }
}

// T-TLS-18-3
#[test]
fn forwarded_guard_failure_lists_the_fields() {
    let mut d = session();
    d.user("Write.");
    d.call_tools(&[(
        "find_tool",
        r#"{"use":"write_file","input":"{\"text\":\"hi\"}"}"#,
    )]);
    let r = &results(&d)[0];
    assert_eq!(
        r.error.as_ref().map(|e| e.code.as_str()),
        Some("tool.input")
    );
    assert_eq!(
        first_text(r),
        "write_file needs the field `path`. Its fields are path, text, append."
    );
    assert!(d.runs.is_empty());
}

// T-TLS-20-1
#[test]
fn use_without_input_does_not_change_the_tool_list_in_v0_2() {
    let mut d = session();
    d.user("Trash it.");
    d.call_tools(&[("find_tool", r#"{"use":"trash_path"}"#)]);
    let r = &results(&d)[0];
    assert_eq!(
        r.error.as_ref().map(|e| e.code.as_str()),
        Some("tool.input")
    );
    assert_eq!(
        first_text(r),
        "trash_path needs the field `path`. Its fields are path."
    );
    d.reply("I need a path.");
    let lists = tool_lists(&d);
    assert!(
        !lists.is_empty() && lists.iter().all(|l| *l == lists[0]),
        "{lists:?}"
    );
}

#[test]
fn find_tool_answers_a_query_and_refuses_what_it_cannot_find() {
    let mut d = session();
    d.user("Find.");
    d.call_tools(&[
        ("find_tool", r#"{"query":"write a file"}"#),
        ("find_tool", r#"{"use":"read_file"}"#),
        ("find_tool", r#"{"use":"zebra"}"#),
        ("find_tool", "{}"),
    ]);
    let r = results(&d);
    assert!(first_text(&r[0]).starts_with("write_file: "), "{:?}", r[0]);
    assert_eq!(
        first_text(&r[1]),
        "read_file is already one of your tools; call it directly."
    );
    assert_eq!(
        first_text(&r[2]),
        "There is no tool named zebra to find. Search with query."
    );
    assert_eq!(first_text(&r[3]), "find_tool needs query or use.");
    assert!(d.runs.is_empty());
}
