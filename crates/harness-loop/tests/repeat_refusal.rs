// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The repeat refusal: the call that runs is the one counted, so key order
//! and coercion hide no repeat, and a fifth identical call is not run.

mod common;
use common::specs::*;
use common::*;
use harness_core::*;

fn results(d: &Driver) -> Vec<ToolResult> {
    let all = d.own().into_iter().filter_map(|e| match &e.event {
        Event::ToolResult(r) => Some(r.clone()),
        _ => None,
    });
    all.collect()
}

fn noted(r: &ToolResult) -> bool {
    let text = r.content.iter().find_map(|b| match b {
        Block::Text { text } => Some(text.as_str()),
        _ => None,
    });
    text.is_some_and(|t| t.ends_with(&format!("\n{}", runtime::REPEAT_NOTE)))
}

/// One step calling read_file with `input`; answered `text` when it runs.
fn round(d: &mut Driver, input: &str, text: &str) -> bool {
    let before = d.runs.len();
    d.call_tools(&[("read_file", input)]);
    if d.runs.len() == before {
        return false;
    }
    let call = d.runs.last().expect("it ran").0.call.clone();
    d.tool_ok(&call, text);
    true
}

// T-TLS-27-1
#[test]
fn third_identical_call_gets_a_note() {
    let mut d = Driver::new(vec![read_file()]);
    d.user("Read it.");
    for _ in 0..3 {
        round(&mut d, r#"{"path":"Design/a.md"}"#, "hello");
    }
    let r = results(&d);
    assert_eq!(
        r.iter().map(noted).collect::<Vec<_>>(),
        [false, false, true]
    );
    let text = match &r[2].content[0] {
        Block::Text { text } => text.clone(),
        other => panic!("{other:?}"),
    };
    assert!(text.ends_with(
        "\nNote: this is the third identical call with the same result. Calling it again will \
         not help. Do something different or answer."
    ));
}

// T-TLS-27-2
#[test]
fn fifth_identical_call_is_not_run() {
    let mut d = Driver::new(vec![read_file()]);
    d.user("Read it.");
    let ran: Vec<bool> = (0..5)
        .map(|_| round(&mut d, r#"{"path":"Design/a.md"}"#, "hello"))
        .collect();
    assert_eq!(ran, [true, true, true, true, false]);
    let fifth = &results(&d)[4];
    assert_eq!(
        fifth.error.as_ref().map(|e| e.code.as_str()),
        Some("tool.repeat")
    );
    assert_eq!(
        fifth.content,
        vec![Block::text(
            "This exact call was made 5 times in a row. It was not run again."
        )]
    );
    let end = d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    });
    let end = end.expect("the turn ended");
    assert_eq!(end.stop, TurnStop::Failed);
    assert_eq!(
        end.error.map(|e| e.code),
        Some(runtime::errors::LOOP_REPEATED_CALLS.into())
    );
}

// T-TLS-27-3
#[test]
fn key_order_and_coercion_do_not_hide_a_repeat() {
    let mut d = Driver::new(vec![read_file()]);
    d.user("Read it.");
    for input in [
        r#"{"path":"a","lines":5}"#,
        r#"{"lines":"5","path":"a"}"#,
        r#"{"lines":5.0,"path":"a"}"#,
    ] {
        round(&mut d, input, "five lines");
    }
    let r = results(&d);
    assert_eq!(
        r.iter().map(noted).collect::<Vec<_>>(),
        [false, false, true]
    );
}
