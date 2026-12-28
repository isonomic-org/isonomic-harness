// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `ask_user` through the host (AGT-14, AGT-15): an answer closes the
//! question once, and a skipped question ends its call ok and the turn
//! goes on.

use harness_core::*;
use harness_host::*;

fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

/// A session whose turn waits on one `ask_user` question with `input`.
fn asking(m: &MemoryHost, a: &Caller, input: &str) -> (SessionId, QuestionId) {
    let made = m
        .host
        .create_session(a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    m.model.calls(&[("ask_user", input)]);
    m.block_on(m.host.send(a, &s, say("Ask me."))).unwrap();
    let open = m.block_on(m.host.open_session(a, &s)).unwrap().questions;
    assert_eq!(open.len(), 1);
    (s, open[0].clone())
}

fn last_result(m: &MemoryHost, s: &SessionId) -> ToolResult {
    let found = m.log(s).into_iter().rev().find_map(|e| match e.event {
        Event::ToolResult(r) => Some(r),
        _ => None,
    });
    found.expect("a tool result")
}

fn last_end(m: &MemoryHost, s: &SessionId) -> Option<TurnEnd> {
    m.log(s).into_iter().rev().find_map(|e| match e.event {
        Event::TurnEnd(t) => Some(t),
        _ => None,
    })
}

// T-AGT-14-3
#[test]
fn answer_closes_the_question_once() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let ask = r#"{"prompt":"Which file?","options":["README.md","NOTES.md"]}"#;
    let (s, q) = asking(&m, &a, ask);
    m.model.text("Reading NOTES.md.");
    let answer = || AnswerInput {
        selected: vec!["2".into()],
        text: None,
        skipped: false,
    };
    let t = Some(m.answer_action(&a, &s, &q));
    m.block_on(m.host.answer_question(&a, &s, &q, answer(), t))
        .unwrap();
    let r = last_result(&m, &s);
    assert_eq!(r.outcome, ToolOutcome::Ok);
    assert_eq!(r.content, vec![Block::text("NOTES.md")]);
    let again = m.block_on(m.host.answer_question(&a, &s, &q, answer(), None));
    assert_eq!(again, Err(HostError::NotFound));
}

// T-AGT-15-1
#[test]
fn dismiss_ends_the_call_and_the_turn_goes_on() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let (s, q) = asking(&m, &a, r#"{"prompt":"Which file?"}"#);
    m.model.text("I will assume README.md.");
    let skipped = AnswerInput {
        selected: Vec::new(),
        text: None,
        skipped: true,
    };
    let t = Some(m.answer_action(&a, &s, &q));
    m.block_on(m.host.answer_question(&a, &s, &q, skipped, t))
        .unwrap();
    let r = last_result(&m, &s);
    assert_eq!(r.outcome, ToolOutcome::Ok);
    assert_eq!(
        r.content,
        vec![Block::text("The person skipped this question.")]
    );
    let end = last_end(&m, &s).expect("the turn ended");
    assert_eq!(end.stop, TurnStop::Done);
    let log = m.log(&s);
    let end_at = log.iter().position(|e| e.event.type_name() == "turn.end");
    let reply = log[..end_at.unwrap()]
        .iter()
        .rev()
        .find_map(|e| match &e.event {
            Event::Assistant(msg) => Some(msg.content.clone()),
            _ => None,
        });
    assert_eq!(reply, Some(vec![Block::text("I will assume README.md.")]));
}
