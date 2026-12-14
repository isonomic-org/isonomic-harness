// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Replies cut at the output limit and empty replies: the calls of a cut
//! reply are answered without running, two in a row end the turn, and an
//! empty reply is asked for again once.

mod common;
use common::*;
use harness_core::*;
use harness_log::{ModelEvent, ModelStop};
use harness_loop::*;

fn kit() -> Vec<ToolSpec> {
    let tool =
        |name: &str, effects: &[Effect]| spec(name, ToolKind::Engine, effects, Concurrency::Serial);
    vec![
        tool("read_file", &[Effect::ReadsPrivateData]),
        tool("fetch_page", &[Effect::IngestsUntrustedContent]),
        tool("send_email", &[Effect::ActsOutward]),
    ]
}

/// A reply that calls `tool` and is cut at the output limit.
fn cut_call(d: &mut Driver, tool: &str, input: &str) -> Vec<Output> {
    d.model(ModelEvent::ToolCall {
        tool: tool.into(),
        input: input.into(),
    });
    d.done(ModelStop::MaxTokens)
}

fn results(d: &Driver) -> Vec<ToolResult> {
    let all = d.own().into_iter().filter_map(|e| match &e.event {
        Event::ToolResult(r) => Some(r.clone()),
        _ => None,
    });
    all.collect()
}

fn turn_end(d: &Driver) -> TurnEnd {
    let end = d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.clone()),
        _ => None,
    });
    end.expect("the turn ended")
}

fn starts(outs: &[Output]) -> usize {
    let n = outs.iter().filter(|o| {
        matches!(
            o,
            Output::RunTool { .. } | Output::Resolve { .. } | Output::CancelTool(_)
        )
    });
    n.count()
}

// T-RUN-19-1
#[test]
fn cut_reply_calls_are_not_run() {
    let mut d = Driver::new(kit());
    d.user("Read a.txt.");
    let first = d.step();
    let outs = cut_call(&mut d, "read_file", r#"{"path":"a.txt"}"#);
    assert_eq!(starts(&d.outs), 0, "{outs:?}");
    let r = results(&d);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].outcome, ToolOutcome::Error);
    assert_eq!(r[0].content, vec![Block::text(runtime::CUT_CALL)]);
    let code = r[0].error.as_ref().map(|e| e.code.as_str());
    assert_eq!(code, Some(runtime::errors::TOOL_CUT_OFF));
    assert_eq!(r[0].duration_ms, None, "it did not run");
    let assistant = d.last_of(|e| match e {
        Event::Assistant(a) => Some(a.clone()),
        _ => None,
    });
    assert_eq!(assistant.unwrap().stop, StopReason::MaxTokens);
    let end = d.last_of(|e| match e {
        Event::StepEnd(s) => Some(s.outcome.clone()),
        _ => None,
    });
    assert_eq!(end, Some(StepOutcome::Complete));
    assert_ne!(d.step(), first, "a new reply step asks");
    assert!(outs.iter().any(|o| matches!(o, Output::Request { .. })));
    // A whole reply after it answers, and the turn ends done.
    d.reply("The file is short.");
    assert_eq!(turn_end(&d).stop, TurnStop::Done);
    assert_eq!(turn_end(&d).steps, 2);
    d.check();
}

// T-RUN-19-2
#[test]
fn empty_reply_retried_once() {
    let mut d = Driver::new(vec![]);
    d.user("Hi");
    let step = d.step();
    let outs = d.done(ModelStop::End);
    let attempt = d.last_of(|e| match e {
        Event::Attempt(a) => Some(a.clone()),
        _ => None,
    });
    let attempt = attempt.expect("an attempt");
    let err = attempt.error.clone().unwrap();
    assert_eq!(err.code, runtime::errors::MODEL_EMPTY);
    assert_eq!(err.message, "The model sent an empty reply.");
    assert!(attempt.will_retry);
    assert_eq!(attempt.retry, 0);
    assert!(d.wakes().is_empty(), "no wait");
    assert!(outs.iter().any(|o| matches!(o, Output::Request { .. })));
    assert_eq!(d.step(), step, "the same step asks again");
    // Only reasoning is empty too: the second empty reply ends the turn.
    d.model(ModelEvent::Reasoning("Hmm.".into()));
    d.done(ModelStop::End);
    let end = turn_end(&d);
    assert_eq!(end.stop, TurnStop::Done);
    assert_eq!(end.reason.as_deref(), Some(runtime::NO_ANSWER));
    assert_eq!(end.usage.input_tokens, 200, "each reply metered once");
    let assistant = d.last_of(|e| match e {
        Event::Assistant(a) => Some(a.clone()),
        _ => None,
    });
    let reasoning = assistant.unwrap().content;
    assert!(matches!(reasoning.as_slice(), [Block::Reasoning { .. }]));
    d.check();
}

// T-RUN-19-3
#[test]
fn two_cut_replies_with_calls_fail_turn() {
    let mut d = Driver::new(kit());
    d.user("Read a.txt.");
    cut_call(&mut d, "read_file", r#"{"path":"a.txt"}"#);
    cut_call(&mut d, "read_file", r#"{"path":"a.txt"}"#);
    let end = turn_end(&d);
    assert_eq!(end.stop, TurnStop::Failed);
    let err = end.error.unwrap();
    assert_eq!(err.code, runtime::errors::MODEL_OUTPUT_LIMIT);
    assert_eq!(
        err.message,
        "The model's reply was cut off twice before it finished a tool call."
    );
    assert_eq!(results(&d).len(), 2, "the results come first");
    assert_eq!(starts(&d.outs), 0);
    // A whole reply between two cut ones starts the count again.
    let mut d = Driver::new(kit());
    d.user("Read a.txt.");
    cut_call(&mut d, "read_file", r#"{"path":"a.txt"}"#);
    d.call_tools(&[("read_file", r#"{"path":"a.txt"}"#)]);
    let call = d.runs[0].0.call.clone();
    d.tool_ok(&call, "Short.");
    cut_call(&mut d, "read_file", r#"{"path":"b.txt"}"#);
    assert!(d.s.running(), "one cut reply in a row");
    d.check();
}

// T-RUN-19-4
#[test]
fn cut_reply_opens_no_approval() {
    let mut d = Driver::new(kit());
    d.user("Read the note and the page, then mail it.");
    d.call_tools(&[
        ("read_file", r#"{"path":"a.txt"}"#),
        ("fetch_page", r#"{"url":"p"}"#),
    ]);
    // The two run one after the other.
    for n in 0..2 {
        let id = d.runs[n].0.call.clone();
        d.tool_ok(&id, "Read.");
    }
    let ran = d.runs.len();
    cut_call(&mut d, "send_email", r#"{"to":"a@example.com"}"#);
    let asked = d
        .own()
        .iter()
        .any(|e| matches!(e.event, Event::ApprovalRequest(_)));
    assert!(!asked, "{:?}", d.types());
    assert_eq!(d.runs.len(), ran);
    let last = results(&d).pop().unwrap();
    assert_eq!(
        last.error.map(|e| e.code),
        Some(runtime::errors::TOOL_CUT_OFF.to_owned())
    );
    // The same call in a whole reply asks.
    d.call_tools(&[("send_email", r#"{"to":"a@example.com"}"#)]);
    let asked = d
        .own()
        .iter()
        .any(|e| matches!(e.event, Event::ApprovalRequest(_)));
    assert!(asked, "{:?}", d.types());
}
