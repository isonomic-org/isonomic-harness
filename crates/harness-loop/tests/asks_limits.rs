// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Limits on asking (AGT-15, AGT-16): after two skipped questions in a
//! turn no third is shown, and a second invalid ask widget call is told
//! to ask in words.

mod common;
use common::*;
use harness_core::ask::{ask_spec, ask_tool_spec};
use harness_core::*;
use harness_loop::*;
use harness_tools::{QuestionSpec, ToolOutput};

/// A chat session with `ask_user` and `ask_amount`; Intel, so titles take
/// no model step.
fn session() -> Driver {
    let ask = spec("ask_user", ToolKind::Engine, &[], Concurrency::Serial);
    let amount = ask_tool_spec(ask_spec("ask_amount").unwrap());
    let mut chat = preset("chat");
    chat.ask.tools.push("ask_amount".into());
    let cfg = Config::new(chat, None, vec![ask, amount]);
    Driver::with_profile(cfg, Profile::Intel)
}

fn question(prompt: &str) -> ToolOutput {
    ToolOutput::Ask(QuestionSpec {
        prompt: prompt.into(),
        options: Vec::new(),
        multiple: false,
        free_text: true,
    })
}

fn count(d: &Driver, kind: &str) -> usize {
    d.own()
        .iter()
        .filter(|e| e.event.type_name() == kind)
        .count()
}

fn last_result(d: &Driver) -> ToolResult {
    let r = d.last_of(|e| match e {
        Event::ToolResult(r) => Some(r.clone()),
        _ => None,
    });
    r.expect("a result")
}

fn text_of(r: &ToolResult) -> String {
    let texts = r.content.iter().filter_map(|b| match b {
        Block::Text { text } => Some(text.as_str()),
        _ => None,
    });
    texts.collect()
}

/// The model asks; the tool asks the person; the person skips.
fn ask_and_skip(d: &mut Driver, prompt: &str) {
    let input = format!("{{\"prompt\":\"{prompt}\"}}");
    d.call_tools(&[("ask_user", &input)]);
    let call = d.runs.last().unwrap().0.call.clone();
    d.send(Input::Tool {
        call,
        output: question(prompt),
    });
    let q = d.last_of(|e| match e {
        Event::Question(q) => Some(q.question.clone()),
        _ => None,
    });
    d.send(Input::Answer(Answer {
        question: q.expect("the question is open"),
        selected: Vec::new(),
        text: None,
        skipped: true,
        reason: None,
        by: Decider {
            scope: DeciderScope::App,
            app: Some(AppId::from("chat")),
        },
    }));
    assert_eq!(
        text_of(&last_result(d)),
        "The person skipped this question."
    );
}

// T-AGT-15-2
#[test]
fn third_question_after_two_dismissals_is_refused() {
    let mut d = session();
    d.user("Plan a trip.");
    ask_and_skip(&mut d, "Which city?");
    ask_and_skip(&mut d, "Which month?");
    assert_eq!(count(&d, "question"), 2);
    d.call_tools(&[("ask_user", r#"{"prompt":"Which hotel?"}"#)]);
    let call = d.runs.last().unwrap().0.call.clone();
    d.send(Input::Tool {
        call,
        output: question("Which hotel?"),
    });
    let r = last_result(&d);
    assert_eq!(r.error.map(|e| e.code), Some(ASK_DISMISSED.to_owned()));
    assert_eq!(count(&d, "question"), 2, "no question event is written");
    d.reply("I will pick for you.");
    d.check();
}

#[test]
fn skips_count_within_one_turn_only() {
    let mut d = session();
    d.user("Plan a trip.");
    ask_and_skip(&mut d, "Which city?");
    ask_and_skip(&mut d, "Which month?");
    d.reply("I will pick for you.");
    d.user("Now the hotel.");
    d.call_tools(&[("ask_user", r#"{"prompt":"Which hotel?"}"#)]);
    let call = d.runs.last().unwrap().0.call.clone();
    d.send(Input::Tool {
        call,
        output: question("Which hotel?"),
    });
    assert_eq!(count(&d, "question"), 3, "a new turn may ask again");
}

// T-AGT-16-1
#[test]
fn second_invalid_ask_says_ask_in_words() {
    let mut d = session();
    d.user("How many guests?");
    let first = r#"{"label":"Guests","min":5,"max":1,"step":1,"decimals":0,"unit":"","unit_position":"after"}"#;
    d.call_tools(&[("ask_amount", first)]);
    let r = last_result(&d);
    assert_eq!(r.error.as_ref().map(|e| e.code.as_str()), Some(ASK_INVALID));
    assert_ne!(
        text_of(&r),
        ASK_IN_WORDS,
        "the first refusal gives the reason"
    );
    let second = r#"{"label":"Guests","min":1,"max":5,"step":0,"decimals":0,"unit":"","unit_position":"after"}"#;
    d.call_tools(&[("ask_amount", second)]);
    let r = last_result(&d);
    assert_eq!(r.error.as_ref().map(|e| e.code.as_str()), Some(ASK_INVALID));
    assert_eq!(text_of(&r), "Ask in words instead.");
}
