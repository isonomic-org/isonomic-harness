// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a request holds after a summary and after the fixed note.

use harness_core::*;
use harness_log::history::{request_for, NOT_SHOWN};
use harness_log::view::{HistoryView, ViewOptions};
use harness_log::Part;
use harness_testkit::{Ctx, Recorder};

fn session_start() -> SessionStart {
    SessionStart {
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
    let c = Compacted {
        through_seq: r.events.last().unwrap().seq,
        trimmed: vec![],
        summary: Some(Summary {
            text: text.into(),
            turns,
            carry: vec![],
        }),
        tokens_before: 900,
        tokens_after: 300,
    };
    r.emit(cx, Event::Compacted(c));
}

// T-RUN-16-3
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
            text: summary.into(),
        },
        Part::Summary {
            text: NOT_SHOWN.into(),
        },
    ];
    assert_eq!(first.content, want);
    // The fourth turn stays whole, then the open one.
    assert_eq!(req.messages.len(), 4);
}
