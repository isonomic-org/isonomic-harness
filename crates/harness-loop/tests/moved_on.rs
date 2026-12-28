// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A message the person sends while an `ask_user` question is open closes
//! the question as moved on (`reason: moved_on`), not as skipped; the turn
//! goes on without an answer, and the message then has its own turn.

mod common;
use common::*;
use harness_core::*;
use harness_loop::*;
use harness_tools::{QuestionSpec, ToolOutput};

/// A turn whose `ask_user` call asks "Which day?" and waits.
/// A session on the chat preset; Intel, so titles take no model step.
fn session() -> Driver {
    let ask = spec("ask_user", ToolKind::Engine, &[], Concurrency::Serial);
    let cfg = Config::new(preset("chat"), None, vec![ask]);
    Driver::with_profile(cfg, Profile::Intel)
}

fn asking() -> (Driver, QuestionId) {
    let mut d = session();
    d.user("Plan a meeting.");
    d.call_tools(&[("ask_user", r#"{"prompt":"Which day?"}"#)]);
    let call = d.runs[0].0.call.clone();
    d.send(Input::Tool {
        call,
        output: ToolOutput::Ask(QuestionSpec {
            prompt: "Which day?".into(),
            options: Vec::new(),
            multiple: false,
            free_text: true,
        }),
    });
    let question = d.last_of(|e| match e {
        Event::Question(q) => Some(q.question.clone()),
        _ => None,
    });
    (d, question.expect("the question is open"))
}

fn answer(d: &Driver) -> Answer {
    let found = d.last_of(|e| match e {
        Event::Answer(a) => Some(a.clone()),
        _ => None,
    });
    found.expect("the question is closed")
}

fn result_text(d: &Driver) -> String {
    let found = d.last_of(|e| match e {
        Event::ToolResult(r) => Some(r.content.clone()),
        _ => None,
    });
    match &found.expect("a result")[..] {
        [Block::Text { text }] => text.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_message_while_a_question_is_open_closes_it_as_moved_on() {
    let (mut d, question) = asking();
    let outs = d.user("Actually, can we talk about the budget?");
    assert!(!outs.iter().any(|o| matches!(o, Output::Refused(_))));
    let a = answer(&d);
    assert_eq!(a.question, question);
    assert!(a.skipped);
    assert_eq!(a.reason, Some(AnswerReason::MovedOn));
    assert_eq!(
        a.by.scope,
        DeciderScope::Host,
        "nothing answers for the person"
    );
    assert_eq!(Event::Answer(a.clone()).revision(), 7);
    assert_eq!(result_text(&d), runtime::MOVED_ON);
    // The turn goes on: the model closes it, and the message then has
    // its own turn.
    assert_eq!(d.requests.len(), 2);
    d.reply("We can pick the day later.");
    let users = d.own().into_iter().filter_map(|e| match &e.event {
        Event::User(u) => match &u.content[..] {
            [Block::Text { text }] => Some(text.clone()),
            _ => None,
        },
        _ => None,
    });
    let users: Vec<String> = users.collect();
    assert_eq!(
        users,
        ["Plan a meeting.", "Actually, can we talk about the budget?"]
    );
    assert_eq!(d.requests.len(), 3, "the message's turn asks the model");
    d.reply("Sure.");
    d.check();
}

#[test]
fn skip_still_reads_as_skipped_with_no_reason() {
    let (mut d, question) = asking();
    d.send(Input::Answer(Answer {
        question,
        selected: Vec::new(),
        text: None,
        skipped: true,
        reason: None,
        by: Decider {
            scope: DeciderScope::App,
            app: Some(AppId::from("chat")),
        },
    }));
    let a = answer(&d);
    assert_eq!((a.skipped, a.reason.clone()), (true, None));
    assert_eq!(Event::Answer(a.clone()).revision(), 1);
    assert_eq!(result_text(&d), "The person skipped this question.");
    let line = serde_json::to_string(&a).unwrap();
    assert!(!line.contains("reason"), "{line}");
}

#[test]
fn a_message_with_no_question_open_waits_as_before() {
    let mut d = session();
    d.user("Hi.");
    d.user("Are you there?");
    assert!(d
        .last_of(|e| matches!(e, Event::Answer(_)).then_some(()))
        .is_none());
    d.reply("Hello.");
    d.reply("Yes.");
    assert_eq!(d.types().iter().filter(|t| *t == "turn.end").count(), 2);
}
