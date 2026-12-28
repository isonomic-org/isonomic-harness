// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A question that waits for the person survives a restart: the new host
//! over the same store lists it, its answer goes on with the turn, and
//! nothing reads it as skipped or the turn as stopped (#182).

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

fn create(m: &MemoryHost, c: &Caller) -> SessionId {
    let made = m
        .host
        .create_session(c, &PresetId::from("test"), CreateOptions::default());
    m.block_on(made).unwrap()
}

/// The host started again over `before`'s session store and presets.
fn restart(before: MemoryHost) -> MemoryHost {
    let (store, presets) = (before.store.clone(), before.presets.clone());
    drop(before);
    let after = MemoryHost::builder().restarted(store, presets).build();
    assert_eq!(after.block_on(after.host.recover()), Ok(1));
    after
}

fn count(m: &MemoryHost, s: &SessionId, kind: &str) -> usize {
    let n = m.log(s).into_iter().filter(|e| e.event.type_name() == kind);
    n.count()
}

/// A session whose turn asks, after a call that already ran in the same
/// step, then waits.
fn asking(m: &MemoryHost, a: &Caller) -> SessionId {
    let s = create(m, a);
    m.model
        .calls(&[("now", "{}"), ("ask_user", "{\"prompt\":\"Which one?\"}")]);
    m.block_on(m.host.send(a, &s, say("Ask me."))).unwrap();
    s
}

// T-AGT-15-3
#[test]
fn open_question_survives_a_restart() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = asking(&m, &a);
    let asked = m.block_on(m.host.open_session(&a, &s)).unwrap().questions;
    assert_eq!(asked.len(), 1);

    let m = restart(m);
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let open = m.block_on(m.host.open_session(&a, &s)).unwrap();
    assert_eq!(open.questions, asked, "the same question still waits");
    assert_eq!(count(&m, &s, "answer"), 0, "nothing answered it");
    assert_eq!(count(&m, &s, "turn.end"), 0, "the turn is still open");
    let (calls, results) = (count(&m, &s, "tool.call"), count(&m, &s, "tool.result"));
    assert_eq!(
        (calls, results),
        (2, 1),
        "only the asked call has no result"
    );

    // Its answer goes on with the turn.
    m.model.text("The first, then.");
    let answer = AnswerInput {
        selected: Vec::new(),
        text: Some("The first.".into()),
        skipped: false,
    };
    let t = Some(m.answer_action(&a, &s, &asked[0]));
    m.block_on(m.host.answer_question(&a, &s, &asked[0], answer, t))
        .unwrap();
    let end = m.log(&s).into_iter().rev().find_map(|e| match e.event {
        Event::TurnEnd(t) => Some(t),
        _ => None,
    });
    assert_eq!(end.map(|t| t.stop), Some(TurnStop::Done));
    assert_eq!(count(&m, &s, "tool.result"), 2);
    let said = m.log(&s).into_iter().rev().find_map(|e| match e.event {
        Event::ToolResult(r) => Some(r),
        _ => None,
    });
    let said = said.expect("the asked call's result");
    assert_eq!(said.outcome, ToolOutcome::Ok);
    assert_eq!(said.content, vec![Block::text("The first.")]);
}

#[test]
fn a_question_beside_a_call_with_no_result_is_sealed_as_before() {
    // The model asks while a client call it made waits for its app: the
    // restart cannot know what that call did, so the turn is sealed.
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = create(&m, &a);
    let note = ToolSpec {
        name: "note".into(),
        description: "Write a note.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: Vec::new(),
        concurrency: Concurrency::Parallel,
        scope: None,
    };
    m.block_on(m.host.register_client_tools(&a, &s, vec![note]))
        .unwrap();
    m.model
        .calls(&[("note", "{}"), ("ask_user", "{\"prompt\":\"Which one?\"}")]);
    m.block_on(m.host.send(&a, &s, say("Ask me."))).unwrap();
    let m = restart(m);
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let open = m.block_on(m.host.open_session(&a, &s)).unwrap();
    assert!(open.questions.is_empty());
    let end = m.log(&s).into_iter().rev().find_map(|e| match e.event {
        Event::TurnEnd(t) => Some(t),
        _ => None,
    });
    assert_eq!(end.map(|t| t.stop), Some(TurnStop::Interrupted));
}

/// The usage each `step.end` and the `turn.end` of a session recorded.
fn usages(m: &MemoryHost, s: &SessionId) -> (Vec<Option<Usage>>, Option<Usage>) {
    let mut steps = Vec::new();
    let mut turn = None;
    for e in m.log(s) {
        match e.event {
            Event::StepEnd(x) => steps.push(x.usage),
            Event::TurnEnd(x) => turn = Some(x.usage),
            _ => {}
        }
    }
    (steps, turn)
}

/// Ask, maybe restart, then answer; the host the turn ended on.
fn answered(restarted: bool) -> (MemoryHost, SessionId) {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = asking(&m, &a);
    let m = if restarted { restart(m) } else { m };
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let q = m.block_on(m.host.open_session(&a, &s)).unwrap().questions[0].clone();
    m.model.text("Noted.");
    let answer = AnswerInput {
        selected: Vec::new(),
        text: Some("This one.".into()),
        skipped: false,
    };
    let t = Some(m.answer_action(&a, &s, &q));
    m.block_on(m.host.answer_question(&a, &s, &q, answer, t))
        .unwrap();
    (m, s)
}

#[test]
fn a_restart_hands_back_no_usage_of_the_waiting_turn() {
    let (live, s1) = answered(false);
    let (after, s2) = answered(true);
    assert_eq!(usages(&live, &s1), usages(&after, &s2));
}

#[test]
fn a_turn_kept_waiting_can_be_stopped() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = asking(&m, &a);
    let m = restart(m);
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.block_on(m.host.cancel(&a, &s)).unwrap();
    let open = m.block_on(m.host.open_session(&a, &s)).unwrap();
    assert!(open.questions.is_empty());
    let end = m.log(&s).into_iter().rev().find_map(|e| match e.event {
        Event::TurnEnd(t) => Some(t),
        _ => None,
    });
    assert_eq!(end.map(|t| t.stop), Some(TurnStop::Cancelled));
    assert_eq!(
        (count(&m, &s, "tool.call"), count(&m, &s, "tool.result")),
        (2, 2)
    );
}

#[test]
fn a_message_sent_while_a_question_waits_closes_it_as_moved_on_even_after_a_restart() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let s = asking(&m, &a);
    let m = restart(m);
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.model.text("We can come back to it.");
    m.model.text("The budget is on track.");
    m.block_on(m.host.send(&a, &s, say("How is the budget?")))
        .unwrap();
    m.run();
    let answer = m.log(&s).into_iter().find_map(|e| match e.event {
        Event::Answer(a) => Some(a),
        _ => None,
    });
    let answer = answer.expect("the question is closed");
    assert!(answer.skipped);
    assert_eq!(answer.reason, Some(AnswerReason::MovedOn));
    let open = m.block_on(m.host.open_session(&a, &s)).unwrap();
    assert!(open.questions.is_empty(), "nothing waits any more");
    // The asking turn closes, then the message has its own turn.
    let ends = m.log(&s).into_iter().filter_map(|e| match e.event {
        Event::TurnEnd(t) => Some(t.stop),
        _ => None,
    });
    let ends: Vec<TurnStop> = ends.collect();
    assert_eq!(ends, [TurnStop::Done, TurnStop::Done]);
    assert_eq!(count(&m, &s, "user"), 2);
}
