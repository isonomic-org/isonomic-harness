// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The edges of the per-turn limits (`docs/components.md`): an ask that
//! reached the app uses its slot however it ends, several asks in one
//! step go to the app one at a time and so stay within the limit, and a
//! display call over the limit is shown as its text only when it has one.

mod common;
use common::*;
use harness_core::ask::{ask_tool_spec, ASK_SPECS};
use harness_core::components::{NOT_SHOWN_LIMIT, SHOWN_AS_TEXT_LIMIT};
use harness_core::*;
use harness_loop::*;
use harness_tools::{ToolDone, ToolOutput};

const TABLE: &str = r#"{"columns": [{"title": "City"}, {"title": "Rain", "numeric": true}], "rows": [["Lisbon", "774"], ["Porto", "1,254"]], "fallback_text": "Lisbon 774, Porto 1,254."}"#;
const BAD_TABLE: &str = r#"{"columns": [{"title": "City"}], "rows": [["Lisbon", "774"]], "fallback_text": "Lisbon 774."}"#;
const NO_TEXT: &str =
    r#"{"kind": "bar", "points": [{"label": "a", "value": 1}, {"label": "b", "value": 2}]}"#;
const BLANK_TEXT: &str = r#"{"kind": "bar", "points": [{"label": "a", "value": 1}, {"label": "b", "value": 2}], "fallback_text": "  "}"#;
const FORM: &str =
    r#"{"title": "Book the table", "fields": [{"name": "name", "label": "Name", "kind": "text"}]}"#;
const DECISIONS: &str = r#"{"decisions": [{"id": "send", "title": "Send it today?", "primary": "Send", "secondary": "Wait"}]}"#;
const ANSWER: &str = r#"{"answered":true,"values":{"name":"Ana"}}"#;

fn chat() -> Driver {
    let mut tools = vec![spec("ask_user", ToolKind::Engine, &[], Concurrency::Serial)];
    tools.extend(ASK_SPECS.iter().map(ask_tool_spec));
    Driver::with(Config::new(preset("chat"), None, tools))
}

fn results(d: &Driver) -> Vec<ToolResult> {
    d.own()
        .iter()
        .filter_map(|e| match &e.event {
            Event::ToolResult(r) => Some(r.clone()),
            _ => None,
        })
        .collect()
}

fn text_of(r: &ToolResult) -> String {
    r.content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn code(r: &ToolResult) -> Option<&str> {
    r.error.as_ref().map(|e| e.code.as_str())
}

/// The model calls `ask_decisions` then `ask_form`, after one ask that
/// reached the app and ended some other way: the first goes to the app,
/// the second is over the limit.
fn then_one_more_ask_goes(d: &mut Driver, why: &str) {
    let (runs, before) = (d.runs.len(), results(d).len());
    d.call_tools(&[("ask_decisions", DECISIONS), ("ask_form", FORM)]);
    assert_eq!(d.runs.len(), runs + 1, "{why}: the first ask is open");
    let call = d.runs[runs].0.call.clone();
    d.tool_ok(&call, ANSWER);
    let got = results(d);
    assert_eq!(got.len(), before + 2, "{why}");
    assert_eq!(code(&got[before + 1]), Some(ASK_LIMIT), "{why}");
    assert_eq!(text_of(&got[before + 1]), "Ask in words instead.");
    assert_eq!(d.runs.len(), runs + 1, "{why}: the limited ask never ran");
}

#[test]
fn an_ask_that_reached_the_app_uses_its_slot_however_it_ends() {
    let mut d = chat();

    // Timed out while its app was gone: the loop writes the result, with
    // no duration, and the slot stays used.
    d.user("Book a table.");
    d.call_tools(&[("ask_form", FORM)]);
    d.send(Input::ClientGone);
    d.advance(600_001);
    d.send(Input::Tick);
    let r = results(&d).pop().unwrap();
    assert_eq!((r.outcome, r.duration_ms), (ToolOutcome::Timeout, None));
    d.send(Input::ClientBack);
    then_one_more_ask_goes(&mut d, "timed out");
    d.reply("I will ask in words.");
    d.reply("Table booking");

    // The app sent back an error: the slot is used too.
    d.user("And the cake?");
    d.call_tools(&[("ask_form", FORM)]);
    let call = d.runs.last().unwrap().0.call.clone();
    d.send(Input::Tool {
        call,
        output: ToolOutput::Done(ToolDone::error("app.failed", "The card did not open.")),
    });
    assert_eq!(code(&results(&d).pop().unwrap()), Some("app.failed"));
    then_one_more_ask_goes(&mut d, "the app's error");
    d.reply("I will ask in words.");
    d.check();
}

#[test]
fn three_asks_in_one_step_go_to_the_app_one_at_a_time() {
    let mut d = chat();
    d.user("Book a table.");
    d.call_tools(&[
        ("ask_form", FORM),
        ("ask_decisions", DECISIONS),
        ("ask_form", FORM),
    ]);
    // Only the first is open; the others wait for its result.
    assert_eq!(d.runs.len(), 1);
    assert!(results(&d).is_empty());
    let first = d.runs[0].0.call.clone();
    d.tool_ok(&first, ANSWER);
    assert_eq!(
        d.runs.len(),
        2,
        "the second opens once the first is answered"
    );
    assert_eq!(results(&d).len(), 1);
    let second = d.runs[1].0.call.clone();
    d.tool_ok(&second, ANSWER);
    let got = results(&d);
    let codes: Vec<Option<&str>> = got.iter().map(code).collect();
    assert_eq!(codes, [None, None, Some(ASK_LIMIT)]);
    assert_eq!(d.runs.len(), 2, "the third never reached the app");
    d.reply("I will ask the rest in words.");
    d.check();
}

#[test]
fn a_display_call_over_the_limit_is_shown_as_its_text_only_if_it_has_one() {
    let mut d = chat();
    d.user("Compare the cities.");
    let over: [(&str, &str); 4] = [
        ("show_chart", NO_TEXT),
        ("show_chart", BLANK_TEXT),
        ("show_table", "{\"rows\": ["),
        ("show_table", BAD_TABLE),
    ];
    let mut calls = vec![("show_table", TABLE); 3];
    calls.extend(over);
    d.call_tools(&calls);
    let got = results(&d);
    assert_eq!(got.len(), 7);
    for r in &got[..3] {
        assert_eq!(r.display, Some(DisplayOutcome::Shown));
    }
    // No text to show: nothing is drawn, and the model is told so.
    for r in &got[3..6] {
        assert_eq!(code(r), Some(DISPLAY_LIMIT));
        assert_eq!(r.display, None);
        assert_eq!(text_of(r), NOT_SHOWN_LIMIT);
    }
    // Invalid, but with a text: that text is shown.
    assert_eq!(code(&got[6]), Some(DISPLAY_LIMIT));
    assert_eq!(got[6].display, Some(DisplayOutcome::Fallback));
    assert_eq!(text_of(&got[6]), SHOWN_AS_TEXT_LIMIT);
    assert!(d.runs.is_empty(), "display calls never reach the app");
    d.reply("Here they are.");
    d.check();
}
