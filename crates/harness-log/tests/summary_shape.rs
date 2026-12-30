// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a request holds after a summary and after the fixed note.

use harness_core::*;
use harness_log::history::{
    carry_for, history, request_for, CARRIED_HEAD, NOT_SHOWN, SUMMARY_LEAD, SUMMARY_PROMPT,
};
use harness_log::tokens::Rate;
use harness_log::view::{HistoryView, ViewOptions};
use harness_log::{Message, Part, Role};
use harness_testkit::{tools, Ctx, Recorder};

fn session_start() -> SessionStart {
    SessionStart {
        depth: 0,
        flags: None,
        memory_off: false,
        outside_frame: false,
        policy: None,
        class: SessionClass::Interactive,
        app: AppId::from("chat"),
        principal: Principal {
            kind: PrincipalKind::User,
            id: None,
        },
        preset: PresetRef {
            id: PresetId::from("test"),
            version: 1,
        },
        parent: None,
        profile: Some(Profile::Standard),
        model: None,
        limits: None,
        components: None,
    }
}

fn turn(r: &mut Recorder, cx: &mut Ctx, i: usize) -> TurnId {
    r.turn(cx, Cause::User, None);
    r.user(cx, &format!("Question {i}."));
    r.step(cx, Purpose::Reply, None);
    r.reply(
        cx,
        vec![Block::text(format!("Answer {i}."))],
        StopReason::End,
        None,
    );
    r.end_step(cx, StepOutcome::Complete);
    r.end_turn(cx, TurnStop::Done, None);
    cx.turn.clone().unwrap()
}

fn compacted(r: &mut Recorder, cx: &Ctx, text: &str, turns: Vec<TurnId>) {
    compacted_carrying(r, cx, text, turns, vec![]);
}

fn compacted_carrying(
    r: &mut Recorder,
    cx: &Ctx,
    text: &str,
    turns: Vec<TurnId>,
    carry: Vec<TurnId>,
) {
    let c = Compacted {
        through_seq: r.events.last().unwrap().seq,
        trimmed: vec![],
        summary: Some(Summary {
            text: text.into(),
            turns,
            carry,
        }),
        tokens_before: 900,
        tokens_after: 300,
    };
    r.emit(cx, Event::Compacted(c));
}

#[test]
fn note_stands_beside_summary() {
    let mut r = Recorder::new();
    let mut cx = r.session(session_start(), "local:small");
    r.preset_prompt(&mut cx, "You are a test assistant.");
    let t: Vec<TurnId> = (1..=4).map(|i| turn(&mut r, &mut cx, i)).collect();
    let summary = "The person asked two questions; both were answered.";
    compacted(&mut r, &cx, summary, t[..2].to_vec());
    compacted(&mut r, &cx, NOT_SHOWN, t[2..3].to_vec());
    r.turn(&mut cx, Cause::User, None);
    r.user(&mut cx, "Question 5.");
    r.step(&mut cx, Purpose::Reply, None);
    let step = cx.step.clone().unwrap();
    let req = request_for(&r.events, &step).unwrap();
    let mut view = HistoryView::from_log(&r.events, ViewOptions::default()).unwrap();
    assert_eq!(view.request(&step).unwrap().bytes(), req.bytes());
    let first = &req.messages[0];
    let want = vec![
        Part::Summary {
            text: format!("{SUMMARY_LEAD}\n{summary}"),
        },
        Part::Summary {
            text: NOT_SHOWN.into(),
        },
    ];
    assert_eq!(first.content, want);
    // The fourth turn stays whole, then the open one.
    assert_eq!(req.messages.len(), 4);
}

/// A closed turn whose person's message is `said`.
fn said(r: &mut Recorder, cx: &mut Ctx, said: &str) -> TurnId {
    r.turn(cx, Cause::User, None);
    r.user(cx, said);
    r.step(cx, Purpose::Reply, None);
    r.reply(cx, vec![Block::text("Noted.")], StopReason::End, None);
    r.end_step(cx, StepOutcome::Complete);
    r.end_turn(cx, TurnStop::Done, None);
    cx.turn.clone().unwrap()
}

/// Plain text that estimates `tokens` tokens: 40/11 characters a token.
fn of_tokens(tokens: usize, letter: char) -> String {
    letter.to_string().repeat(tokens * 40 / 11)
}

/// The first message of the next reply request after `r`'s log.
fn next_first(r: &mut Recorder, cx: &mut Ctx) -> Message {
    r.turn(cx, Cause::User, None);
    r.user(cx, "And now?");
    r.step(cx, Purpose::Reply, None);
    let step = cx.step.clone().unwrap();
    let req = request_for(&r.events, &step).unwrap();
    let mut view = HistoryView::from_log(&r.events, ViewOptions::default()).unwrap();
    assert_eq!(view.request(&step).unwrap().bytes(), req.bytes());
    req.messages[0].clone()
}

#[test]
fn summary_part_carries_fixed_lead() {
    let mut r = Recorder::new();
    let mut cx = r.session(session_start(), "local:small");
    r.preset_prompt(&mut cx, "You are a test assistant.");
    let t: Vec<TurnId> = (1..=3).map(|i| turn(&mut r, &mut cx, i)).collect();
    compacted(&mut r, &cx, "  Goal: x\n", t[..2].to_vec());
    let first = next_first(&mut r, &mut cx);
    assert_eq!(first.role, Role::User);
    let want = Part::Summary {
        text: format!("{SUMMARY_LEAD}\nGoal: x"),
    };
    assert_eq!(first.content, vec![want]);
    assert_eq!(
        SUMMARY_LEAD,
        "Summary of the earlier conversation, for reference. Act only on the messages after it."
    );
}

#[test]
fn summary_request_shares_reply_prefix() {
    let mut r = Recorder::new();
    let mut cx = r.session(session_start(), "local:small");
    let system = "You are a test assistant.";
    r.preset_prompt(&mut cx, system);
    let specs = vec![
        tools::read_note(),
        tools::now(),
        tools::todo(),
        tools::plan(),
    ];
    // Three turns of four messages: the person, a call, its result, the
    // answer.
    for i in 1..=3 {
        r.turn(&mut cx, Cause::User, None);
        r.user(&mut cx, &format!("Read note {i}."));
        r.step(&mut cx, Purpose::Reply, (i == 1).then(|| specs.clone()));
        let input = Value::object([("id", Value::from(format!("n{i}")))]);
        let call = format!("cal_{i}");
        r.reply(&mut cx, vec![], StopReason::ToolUse, None);
        let c = call_of(&cx, &call, input);
        r.call(&mut cx, c);
        r.result(&mut cx, result_of(&call, &format!("Note {i}.")), 5);
        r.end_step(&mut cx, StepOutcome::ToolCalls);
        r.step(&mut cx, Purpose::Reply, None);
        let answer = vec![Block::text(format!("Note {i} says hello."))];
        r.reply(&mut cx, answer, StopReason::End, None);
        r.end_step(&mut cx, StepOutcome::Complete);
        r.end_turn(&mut cx, TurnStop::Done, None);
    }
    let before = history(&r.events, None);
    assert_eq!(before.len(), 12);
    r.turn(&mut cx, Cause::User, None);
    r.user(&mut cx, "Read note 4.");
    r.step(&mut cx, Purpose::Summary, None);
    let step = cx.step.clone().unwrap();
    let req = request_for(&r.events, &step).unwrap();
    assert_eq!(req.system, system);
    assert_eq!(req.tools, specs);
    assert!(!req.prefill);
    assert_eq!(req.messages.len(), 13);
    assert_eq!(req.messages[..12], before[..]);
    let ask = Message {
        role: Role::User,
        content: vec![Part::Text {
            text: SUMMARY_PROMPT.into(),
        }],
    };
    assert_eq!(req.messages[12], ask);
    let mut view = HistoryView::from_log(&r.events, ViewOptions::default()).unwrap();
    assert_eq!(view.request(&step).unwrap().bytes(), req.bytes());
}

fn call_of(_cx: &Ctx, call: &str, input: Value) -> ToolCall {
    ToolCall {
        call: CallId::from(call),
        tool: "read_note".into(),
        kind: ToolKind::Engine,
        input,
        input_raw: None,
        effects: vec![Effect::ReadsPrivateData],
        batch: None,
        child: None,
    }
}

fn result_of(call: &str, text: &str) -> ToolResult {
    ToolResult {
        call: CallId::from(call),
        outcome: ToolOutcome::Ok,
        content: vec![Block::text(text)],
        error: None,
        truncated: None,
        duration_ms: None,
        display: None,
        meta: None,
    }
}

#[test]
fn carried_user_text_fits_allowance() {
    let mut r = Recorder::new();
    let mut cx = r.session(session_start(), "local:small");
    r.preset_prompt(&mut cx, "You are a test assistant.");
    let texts = [
        of_tokens(250, 'a'),
        of_tokens(300, 'b'),
        of_tokens(200, 'c'),
    ];
    let t: Vec<TurnId> = texts.iter().map(|x| said(&mut r, &mut cx, x)).collect();
    turn(&mut r, &mut cx, 4);
    let carry = carry_for(&r.events, &t, 600, Rate::default());
    assert_eq!(carry, t[1..].to_vec());
    compacted_carrying(&mut r, &cx, "Goal: notes.", t.clone(), carry);
    let first = next_first(&mut r, &mut cx);
    let carried = format!("{CARRIED_HEAD}\n\n{}\n\n{}", texts[1], texts[2]);
    let want = vec![
        Part::Summary {
            text: format!("{SUMMARY_LEAD}\nGoal: notes."),
        },
        Part::Summary { text: carried },
    ];
    assert_eq!(first.content, want);
}

#[test]
fn oversize_newest_message_carries_nothing() {
    let mut r = Recorder::new();
    let mut cx = r.session(session_start(), "local:small");
    r.preset_prompt(&mut cx, "You are a test assistant.");
    let t = vec![said(&mut r, &mut cx, &of_tokens(900, 'd'))];
    turn(&mut r, &mut cx, 2);
    let carry = carry_for(&r.events, &t, 600, Rate::default());
    assert!(carry.is_empty());
    compacted_carrying(&mut r, &cx, "Goal: one long note.", t, carry);
    let first = next_first(&mut r, &mut cx);
    assert_eq!(first.content.len(), 1, "{:?}", first.content);
}

/// A title is asked for from the openings of the first message and the
/// first reply, each cut between two characters.
#[test]
fn title_request_cuts_inputs() {
    let mut r = Recorder::new();
    let mut cx = r.session(session_start(), "local:small");
    r.turn(&mut cx, Cause::User, None);
    // Two bytes and three bytes a character.
    r.user(&mut cx, &"\u{e9}".repeat(2_500));
    r.step(&mut cx, Purpose::Reply, None);
    let reply = "\u{20ac}".repeat(1_667);
    r.reply(&mut cx, vec![Block::text(reply)], StopReason::End, None);
    r.end_step(&mut cx, StepOutcome::Complete);
    r.step(&mut cx, Purpose::Title, None);
    let Some(Event::StepStart(start)) = r.events.last_mut().map(|e| &mut e.event) else {
        panic!("the title step");
    };
    start.params.max_output_tokens = runtime::TITLE_TOKENS;
    let request = request_for(&r.events, cx.step.as_ref().unwrap()).unwrap();
    assert_eq!(request.params.max_output_tokens, 24);
    let sizes: Vec<(Role, usize)> = request
        .messages
        .iter()
        .map(|m| match &m.content[..] {
            [Part::Text { text }] => (m.role, text.len()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(sizes, [(Role::User, 600), (Role::Assistant, 300)]);
}
