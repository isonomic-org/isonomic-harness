// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A decision or an answer that the session's loop does not take, because
//! another one reached the loop first, while the host still lists the
//! approval or the question as open: its caller is refused, nothing is
//! logged twice, and nothing is remembered.

use crate::*;
use harness_core::*;
use harness_loop::{Input as LoopInput, Output};

fn text(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

fn count(m: &MemoryHost, s: &SessionId, name: &str) -> usize {
    let log = m.log(s);
    log.iter().filter(|e| e.event.type_name() == name).count()
}

/// The loop takes `input` and the host does not hear of it yet, as when
/// another call is between its own feed and its flush.
fn first(m: &MemoryHost, s: &SessionId, input: LoopInput) {
    let slot = m.host.0.slot(s).unwrap();
    let outs = m.host.0.feed(&slot, input);
    let refused = outs.iter().any(|o| matches!(o, Output::Refused(_)));
    assert!(!refused, "the first one is taken: {outs:?}");
}

#[test]
fn a_decision_the_loop_already_took_answers_already_decided() {
    let m = MemoryHost::new();
    let chat = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let opts = CreateOptions::default();
    let made = m.host.create_session(&chat, &PresetId::from("test"), opts);
    let s = m.block_on(made).unwrap();
    let spec = ToolSpec {
        name: "post".into(),
        description: "Post a message.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: vec![Effect::ActsOutward],
        concurrency: Concurrency::Serial,
        scope: None,
    };
    let registered = m.host.register_client_tools(&chat, &s, vec![spec]);
    m.block_on(registered).unwrap();
    m.model.calls(&[("post", "{\"text\":\"hi\"}")]);
    m.block_on(m.host.send(&chat, &s, text("Post hi.")))
        .unwrap();
    let pending = m.block_on(m.host.list_approvals(&chat)).unwrap();
    let p = pending.iter().find(|p| p.session == s).unwrap();
    let id = p.request.approval.clone();
    first(
        &m,
        &s,
        LoopInput::Decision(ApprovalDecision {
            approval: id.clone(),
            decision: Decision::Deny,
            basis: Basis::User,
            by: chat.decider(),
            answer: None,
            reason: None,
            remember: None,
        }),
    );
    // The host still lists it, so this call gets as far as the loop.
    let listed = m.block_on(m.host.list_approvals(&chat)).unwrap();
    assert!(listed.iter().any(|p| p.request.approval == id));
    let t = m.user_action(&chat, &s, &id);
    let allow = DecisionInput::Allow;
    let late = m
        .host
        .decide_approval(&chat, &s, &id, allow, Some(Remember::Session), Some(t));
    assert_eq!(m.block_on(late), Err(HostError::AlreadyDecided));
    assert_eq!(count(&m, &s, "approval.decision"), 1);
    // The allow it carried is not remembered for the session.
    let st = crate::exec::lock(&m.host.0.state);
    assert!(st.session_allows.iter().all(|a| a.session != s));
}

#[test]
fn an_answer_the_loop_already_took_answers_not_found() {
    let m = MemoryHost::new();
    let chat = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let opts = CreateOptions::default();
    let made = m.host.create_session(&chat, &PresetId::from("chat"), opts);
    let s = m.block_on(made).unwrap();
    m.model
        .calls(&[("ask_user", "{\"prompt\":\"Which day?\"}")]);
    m.block_on(m.host.send(&chat, &s, text("Plan a meeting.")))
        .unwrap();
    let open = m.block_on(m.host.open_session(&chat, &s)).unwrap();
    let q = open.questions[0].clone();
    first(
        &m,
        &s,
        LoopInput::Answer(Answer {
            question: q.clone(),
            selected: Vec::new(),
            text: Some("Monday".into()),
            skipped: false,
            reason: None,
            by: chat.decider(),
        }),
    );
    let t = m.answer_action(&chat, &s, &q);
    let answer = AnswerInput {
        selected: Vec::new(),
        text: Some("Friday".into()),
        skipped: false,
    };
    let late = m.host.answer_question(&chat, &s, &q, answer, Some(t));
    assert_eq!(m.block_on(late), Err(HostError::NotFound));
    assert_eq!(count(&m, &s, "answer"), 1);
}
