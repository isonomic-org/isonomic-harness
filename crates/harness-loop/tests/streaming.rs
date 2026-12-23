// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Streaming a call while the model writes it: the call's id is minted at
//! its first input fragment, show and ask calls stream their input as
//! `tool_input` deltas that name the call and the tool, and a running
//! tool's output streams as `tool_output` deltas. Nothing is recorded from
//! a fragment: the call as recorded is the truth (`docs/display.md`).

mod common;
use common::*;
use harness_core::*;
use harness_log::ModelEvent;
use harness_loop::*;

fn tools() -> Vec<ToolSpec> {
    vec![
        spec(
            "send_email",
            ToolKind::Engine,
            &[Effect::ActsOutward],
            Concurrency::Serial,
        ),
        spec("lookup", ToolKind::Engine, &[], Concurrency::Parallel),
    ]
}

fn driver() -> Driver {
    Driver::with(Config::new(preset("chat"), None, tools()))
}

fn fragment(d: &mut Driver, index: u32, tool: &str, text: &str) -> Vec<Output> {
    d.model(ModelEvent::ToolInput {
        index,
        tool: tool.into(),
        text: text.into(),
    })
}

fn deltas(outs: &[Output]) -> Vec<LiveDelta> {
    outs.iter()
        .filter_map(|o| match o {
            Output::Delta(d) => Some(d.clone()),
            _ => None,
        })
        .collect()
}

fn recorded(d: &Driver) -> Vec<ToolCall> {
    d.own()
        .iter()
        .filter_map(|e| match &e.event {
            Event::ToolCall(c) => Some(c.clone()),
            _ => None,
        })
        .collect()
}

const TABLE: &str = r#"{"columns": [{"title": "City"}, {"title": "Rain", "numeric": true}], "rows": [["Lisbon", "774"], ["Porto", "1,254"]], "fallback_text": "Lisbon 774, Porto 1,254."}"#;

#[test]
fn a_show_call_streams_its_input_under_the_id_it_is_recorded_with() {
    let mut d = driver();
    d.user("Show me.");
    let (head, tail) = TABLE.split_at(20);
    let first = deltas(&fragment(&mut d, 0, "show_table", head));
    let second = deltas(&fragment(&mut d, 0, "show_table", tail));
    assert_eq!(first.len(), 1);
    let (a, b) = (&first[0], &second[0]);
    assert_eq!(a.kind, DeltaKind::ToolInput);
    assert_eq!(a.tool.as_deref(), Some("show_table"));
    assert_eq!(a.block, 0, "the call's place in the step");
    assert_eq!(a.text, head);
    assert_eq!(a.call, b.call, "one id for every fragment of a call");
    let id = a.call.clone().expect("the call is named");
    d.model(ModelEvent::ToolCall {
        tool: "show_table".into(),
        input: TABLE.into(),
    });
    d.done(harness_log::ModelStop::ToolUse);
    let calls = recorded(&d);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].call, id, "recorded under the id the deltas named");
    d.reply("There it is.");
    d.check();
}

#[test]
fn only_show_and_ask_calls_stream_and_every_call_keeps_its_early_id() {
    let mut d = driver();
    d.user("Look it up, then email.");
    assert!(deltas(&fragment(&mut d, 0, "lookup", r#"{"q":"#)).is_empty());
    assert!(deltas(&fragment(&mut d, 1, "send_email", "{}")).is_empty());
    let shown = deltas(&fragment(&mut d, 2, "show_table", "{"));
    assert_eq!(shown[0].block, 2);
    for (tool, input) in [
        ("lookup", r#"{"q":"x"}"#),
        ("send_email", "{}"),
        ("show_table", TABLE),
    ] {
        d.model(ModelEvent::ToolCall {
            tool: tool.into(),
            input: input.into(),
        });
    }
    d.done(harness_log::ModelStop::ToolUse);
    let calls = recorded(&d);
    let ids: Vec<&str> = calls.iter().map(|c| c.call.as_str()).collect();
    assert_eq!(ids, ["cal_0001", "cal_0002", "cal_0003"], "minted in order");
    assert_eq!(shown[0].call.as_ref(), Some(&calls[2].call));
}

#[test]
fn a_call_recorded_under_another_tool_gets_a_new_id() {
    let mut d = driver();
    d.user("Show me.");
    let early = deltas(&fragment(&mut d, 0, "show_table", "{"))[0]
        .call
        .clone();
    d.model(ModelEvent::ToolCall {
        tool: "lookup".into(),
        input: "{}".into(),
    });
    d.done(harness_log::ModelStop::ToolUse);
    let calls = recorded(&d);
    assert_ne!(Some(&calls[0].call), early.as_ref());
}

#[test]
fn a_retried_reply_mints_new_ids() {
    let mut d = driver();
    d.user("Show me.");
    let before = deltas(&fragment(&mut d, 0, "show_table", "{"))[0]
        .call
        .clone();
    let mut err = ErrorInfo::new("model.overloaded", "Busy.");
    err.transient = true;
    d.model_error(err);
    // The retry waits for its wake.
    d.wait_out();
    let after = deltas(&fragment(&mut d, 0, "show_table", "{"))[0]
        .call
        .clone();
    assert_ne!(before, after, "the failed attempt's call is not this one");
    d.model(ModelEvent::ToolCall {
        tool: "show_table".into(),
        input: TABLE.into(),
    });
    d.done(harness_log::ModelStop::ToolUse);
    assert_eq!(Some(recorded(&d)[0].call.clone()), after);
    d.reply("There.");
    d.check();
}

#[test]
fn text_deltas_name_no_call() {
    let mut d = driver();
    d.user("Hi.");
    let out = deltas(&d.model(ModelEvent::Text("Hel".into())));
    assert_eq!((out[0].call.clone(), out[0].tool.clone()), (None, None));
    let line = serde_json::to_string(&out[0]).unwrap();
    assert!(
        !line.contains("\"call\"") && !line.contains("\"tool\""),
        "{line}"
    );
}

#[test]
fn a_running_tool_streams_its_output_and_nothing_else_does() {
    let mut d = driver();
    d.user("Look it up.");
    d.call_tools(&[("lookup", r#"{"q":"x"}"#)]);
    let id = d.runs[0].0.call.clone();
    let out = deltas(&d.send(Input::ToolProgress {
        call: id.clone(),
        text: "line 1\n".into(),
    }));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, DeltaKind::ToolOutput);
    assert_eq!(out[0].call.as_ref(), Some(&id));
    assert_eq!(out[0].tool.as_deref(), Some("lookup"));
    assert_eq!(out[0].text, "line 1\n");
    let events = d.own().len();
    d.tool_ok(&id, "Found.");
    // Once it ended, its output is refused.
    let late = d.send(Input::ToolProgress {
        call: id,
        text: "late".into(),
    });
    assert_eq!(late, [Output::Refused(Refusal::NotOpen)]);
    assert!(
        d.own().len() > events,
        "the result is recorded, the output never"
    );
    d.reply("Found it.");
    d.check();
}

#[test]
fn after_a_resume_no_id_minted_early_is_given_again() {
    let mut d = driver();
    d.user("Show me.");
    // cal_0001 is minted for an attempt that fails; cal_0002 is recorded.
    fragment(&mut d, 0, "show_table", "{");
    let mut err = ErrorInfo::new("model.overloaded", "Busy.");
    err.transient = true;
    d.model_error(err);
    // The retry waits for its wake.
    d.wait_out();
    fragment(&mut d, 0, "show_table", "{");
    d.model(ModelEvent::ToolCall {
        tool: "show_table".into(),
        input: TABLE.into(),
    });
    d.done(harness_log::ModelStop::ToolUse);
    d.reply("There.");
    assert_eq!(recorded(&d)[0].call.as_str(), "cal_0002");
    let cfg = Config::new(preset("chat"), Some(Profile::Standard), tools());
    let events = d.s.events().to_vec();
    let (s, outs) = Session::resume(cfg, SessionId::from("ses_0001"), events, d.now);
    let mut r = Driver {
        s,
        now: d.now,
        requests: Vec::new(),
        runs: Vec::new(),
        outs,
    };
    r.user("Look it up.");
    r.call_tools(&[("lookup", "{}")]);
    let ids: Vec<String> = recorded(&r).iter().map(|c| c.call.to_string()).collect();
    assert_eq!(ids, ["cal_0002", "cal_0003"]);
}
