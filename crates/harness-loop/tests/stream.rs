// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Streaming: a cancel seals the text streamed so far, and an event of a
//! step that is not running produces nothing.

mod common;
use common::*;
use harness_core::*;
use harness_log::ModelEvent;
use harness_loop::*;

// T-RUN-20-2
#[test]
fn cancel_seals_partial_text() {
    let mut d = Driver::new(vec![]);
    d.user("What is the answer?");
    d.model(ModelEvent::Text("The answer is".into()));
    d.send(Input::Cancel);
    let assistant = d.last_of(|e| match e {
        Event::Assistant(a) => Some(a.clone()),
        _ => None,
    });
    let assistant = assistant.expect("the partial reply is written");
    assert_eq!(assistant.content, vec![Block::text("The answer is")]);
    assert_eq!(assistant.stop, StopReason::Cancelled);
    let stop = d.last_of(|e| match e {
        Event::TurnEnd(t) => Some(t.stop.clone()),
        _ => None,
    });
    assert_eq!(stop, Some(TurnStop::Cancelled));
    // The sealed text stays in history.
    assert!(texts(&d.history()).contains(&"The answer is".to_string()));
    d.check();
}

// T-RUN-20-3
#[test]
fn late_stream_event_is_dropped() {
    let now = spec("now", ToolKind::Engine, &[], Concurrency::Parallel);
    let mut d = Driver::new(vec![now]);
    d.user("What time is it, three times?");
    for n in 0..3 {
        d.call_tools(&[("now", "{}")]);
        let call = d.runs[n].0.call.clone();
        d.tool_ok(&call, "10:00");
    }
    assert_eq!(d.requests.len(), 4, "step four is running");
    let s3 = d.requests[2].0.clone();
    let before = d.s.events().len();
    let outs = d.send(Input::Model {
        step: s3,
        event: ModelEvent::Text("x".into()),
    });
    assert!(outs.is_empty(), "{outs:?}");
    assert_eq!(d.s.events().len(), before);
    d.reply("Ten o'clock.");
    d.check();
}
