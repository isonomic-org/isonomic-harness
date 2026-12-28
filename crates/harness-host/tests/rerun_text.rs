// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session whose model wrote its calls as reply text re-runs from its
//! own log to the same log: the calls go back as text, so they are read
//! out and answered again as they were.

use harness_core::*;
use harness_host::rerun::{derive, first_difference, normalise, rerun};
use harness_host::scripted::Events;
use harness_host::*;
use harness_log::{ModelEvent, ModelStop};

fn text_reply(m: &MemoryHost, parts: &[&str]) {
    let mut events: Events = parts
        .iter()
        .map(|p| Ok(ModelEvent::Text((*p).into())))
        .collect();
    events.push(Ok(harness_host::scripted::done(ModelStop::End)));
    m.model.push(events);
}

fn calls_in(events: &Events) -> usize {
    let call = |e: &&Result<ModelEvent, ErrorInfo>| matches!(e, Ok(ModelEvent::ToolCall { .. }));
    events.iter().filter(call).count()
}

#[test]
fn a_session_with_calls_written_as_text_re_runs_from_its_log() {
    let m = MemoryHost::with(memory_config());
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    // A call that is read and runs, streamed in pieces, with text after it.
    text_reply(
        &m,
        &[
            "Let me check. <tool_",
            "call><function=now></function></tool_call>",
            "\n  One moment. ",
        ],
    );
    // One to a tool not offered, alone in its reply.
    text_reply(
        &m,
        &["<tool_call>{\"name\": \"dance\", \"arguments\": {}}</tool_call>"],
    );
    // One that cannot be read, after white space-led text.
    text_reply(&m, &["  Sorry.\n\nAgain: <tool_call> <function=rea"]);
    m.model.text("Done.");
    let input = Input {
        content: vec![Block::text("What time is it?")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(&a, &s, input)).unwrap();
    m.run();
    let logged = m.log(&s);
    let results: Vec<&ToolResult> = (logged.iter())
        .filter_map(|e| match &e.event {
            Event::ToolResult(r) => Some(r),
            _ => None,
        })
        .collect();
    assert_eq!(results.len(), 3, "three calls answered");
    let repaired = |r: &ToolResult| r.meta.as_ref().and_then(|m| m.get("repaired")).cloned();
    assert!(results
        .iter()
        .all(|r| repaired(r) == Some(Value::from("text"))));
    let codes: Vec<Option<&str>> = (results.iter())
        .map(|r| r.error.as_ref().map(|e| e.code.as_str()))
        .collect();
    assert_eq!(codes, [None, Some("tool.unknown"), Some("tool.input")]);
    let script = derive(&logged).expect("a script");
    // The calls go back as reply text, not as calls.
    assert!(script.replies.iter().all(|(_, ev)| calls_in(ev) == 0));
    let produced = rerun(script).expect("it re-runs");
    let diff = first_difference(&normalise(&logged), &normalise(&produced));
    assert_eq!(diff, None);
}
