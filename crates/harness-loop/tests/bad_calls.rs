// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Calls that cannot run: an unknown name with a hint and the pointer to
//! `find_tool`, input text cut off, a cell tool, and three steps in a row
//! of nothing but bad calls.

mod common;
use common::specs::*;
use common::*;
use harness_core::*;
use harness_log::{ModelEvent, ModelStop};
use harness_loop::*;

fn results(d: &Driver) -> Vec<ToolResult> {
    let all = d.own().into_iter().filter_map(|e| match &e.event {
        Event::ToolResult(r) => Some(r.clone()),
        _ => None,
    });
    all.collect()
}

fn text(r: &ToolResult) -> String {
    match r.content.first() {
        Some(Block::Text { text }) => text.clone(),
        other => panic!("{other:?}"),
    }
}

fn code(r: &ToolResult) -> Option<&str> {
    r.error.as_ref().map(|e| e.code.as_str())
}

fn turn_end(d: &Driver) -> Option<TurnEnd> {
    d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    })
}

fn offered_with_trash_left_out() -> Driver {
    let mut cfg = Config::new(
        preset("test"),
        None,
        vec![read_file(), write_file(), find_tool()],
    );
    cfg.findable = vec![trash_path()];
    Driver::with(cfg)
}

// T-TLS-08-2
#[test]
fn unknown_tool_result_has_hint_and_find_pointer() {
    let mut d = offered_with_trash_left_out();
    d.user("Tidy up.");
    d.call_tools(&[("write_files", "{}"), ("trash_path", r#"{"path":"a"}"#)]);
    let r = results(&d);
    assert_eq!(
        text(&r[0]),
        "There is no tool named write_files. Did you mean write_file?"
    );
    assert_eq!(
        text(&r[1]),
        "There is no tool named trash_path. Use find_tool with use \"trash_path\"."
    );
    assert!(r.iter().all(|r| code(r) == Some("tool.unknown")));
    assert!(d.runs.is_empty(), "nothing ran");
}

// T-TLS-08-3
#[test]
fn three_steps_of_bad_names_end_the_turn() {
    let mut d = offered_with_trash_left_out();
    d.user("Go.");
    for name in ["nope_a", "nope_b", "nope_c"] {
        assert!(turn_end(&d).is_none());
        d.call_tools(&[(name, "{}")]);
    }
    let end = turn_end(&d).expect("the turn ended");
    assert_eq!(end.stop, TurnStop::Failed);
    assert_eq!(end.error.map(|e| e.code), Some("loop.bad_calls".into()));

    let mut d = offered_with_trash_left_out();
    d.user("Go.");
    d.call_tools(&[("nope_a", "{}")]);
    d.call_tools(&[("read_file", r#"{"path":"a"}"#)]);
    let call = d.runs.last().expect("it ran").0.call.clone();
    d.tool_ok(&call, "a");
    d.call_tools(&[("nope_b", "{}")]);
    d.call_tools(&[("nope_c", "{}")]);
    assert!(
        turn_end(&d).is_none(),
        "a valid call in step two clears the strikes"
    );
}

// T-TLS-09-2
#[test]
fn cut_off_input_is_refused_with_tool_cut() {
    let mut d = offered_with_trash_left_out();
    d.user("Write it.");
    d.model(ModelEvent::ToolCall {
        tool: "write_file".into(),
        input: r#"{"path":"Design/a.md","text":"hello"#.into(),
    });
    d.done(ModelStop::MaxTokens);
    let r = &results(&d)[0];
    assert_eq!(r.outcome, ToolOutcome::Error);
    assert_eq!(code(r), Some("tool.cut"));
    assert_eq!(
        text(r),
        "The call to write_file was cut off before its input ended. Make the call again with \
         a shorter input. Write the file in parts with append."
    );
    assert!(d.runs.is_empty());
}

#[test]
fn parsing_call_in_cut_reply_keeps_runtime_text() {
    let mut d = offered_with_trash_left_out();
    d.user("Read it.");
    d.model(ModelEvent::ToolCall {
        tool: "read_file".into(),
        input: r#"{"path":"a"}"#.into(),
    });
    d.done(ModelStop::MaxTokens);
    let r = &results(&d)[0];
    assert_eq!(code(r), Some(runtime::errors::TOOL_CUT_OFF));
    assert_eq!(text(r), runtime::CUT_CALL);
}

// T-TLS-29-1
#[test]
fn cell_tool_call_is_refused_until_cells_exist() {
    let cell = ToolSpec {
        kind: ToolKind::Cell,
        ..fields("run_code", &[], &[("code", "string", true)])
    };
    let mut d = Driver::new(vec![cell]);
    d.user("Add.");
    d.call_tools(&[("run_code", r#"{"code":"1+1"}"#)]);
    let r = &results(&d)[0];
    assert_eq!(r.outcome, ToolOutcome::Denied);
    assert_eq!(text(r), "Cell tools are not available yet.");
    assert!(d.runs.is_empty());
}
