// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Plan mode in the loop (AGT-17): the mode is a `session.status`, the
//! model is told by notice, a changing call is refused, and an ok `plan`
//! call becomes the person's review.

mod common;
use common::*;
use harness_core::*;
use harness_loop::mode::{mode_of, PLAN_APPROVED, REVIEW_PROMPT};
use harness_loop::notice::{PLAN_MODE_OFF, PLAN_MODE_ON};
use harness_loop::*;
use harness_policy::unattended::PLAN_READ_ONLY;

fn session() -> Driver {
    let tools = vec![
        spec("plan", ToolKind::Engine, &[], Concurrency::Serial),
        spec(
            "note",
            ToolKind::Engine,
            &[Effect::ModifiesData],
            Concurrency::Serial,
        ),
    ];
    Driver::with_profile(Config::new(preset("chat"), None, tools), Profile::Intel)
}

fn notices(d: &Driver) -> Vec<String> {
    let found = d.own().into_iter().filter_map(|e| match &e.event {
        Event::System(s) if s.origin == SystemOrigin::Notice => Some(s.text.clone()),
        _ => None,
    });
    found.collect()
}

fn last_result(d: &Driver) -> ToolResult {
    let r = d.last_of(|e| match e {
        Event::ToolResult(r) => Some(r.clone()),
        _ => None,
    });
    r.expect("a result")
}

fn mode(d: &Driver) -> Mode {
    let events: Vec<SessionEvent> = d.own().into_iter().cloned().collect();
    mode_of(&events)
}

#[test]
fn plan_mode_refuses_changes_and_the_review_turns_it_off() {
    let mut d = session();
    d.send(Input::Mode(Mode::Plan));
    d.send(Input::Mode(Mode::Plan));
    assert_eq!(mode(&d), Mode::Plan);
    d.user("Tidy the notes.");
    assert_eq!(notices(&d), [PLAN_MODE_ON], "once, before the first step");

    // A changing call is refused, with nothing asked of the person.
    d.call_tools(&[("note", "{}")]);
    let r = last_result(&d);
    assert_eq!(r.outcome, ToolOutcome::Denied);
    assert_eq!(r.error.map(|e| e.code), Some("plan.read_only".into()));
    assert_eq!(r.content, vec![Block::text(PLAN_READ_ONLY)]);

    // The plan goes to the person for review.
    d.call_tools(&[("plan", r#"{"steps":["Read","Tidy"]}"#)]);
    let call = d.runs.last().unwrap().0.call.clone();
    d.tool_ok(&call, "Recorded.");
    let q = d.last_of(|e| match e {
        Event::Question(q) => Some(q.clone()),
        _ => None,
    });
    let q = q.expect("the review");
    assert_eq!(q.prompt, REVIEW_PROMPT);
    d.send(Input::Answer(Answer {
        question: q.question,
        selected: vec!["1".into()],
        text: None,
        skipped: false,
        reason: None,
        by: Decider {
            scope: DeciderScope::App,
            app: Some(AppId::from("chat")),
        },
    }));
    assert_eq!(last_result(&d).content, vec![Block::text(PLAN_APPROVED)]);
    assert_eq!(mode(&d), Mode::Normal);
    d.reply("Done planning.");
    d.check();
}

#[test]
fn turning_plan_mode_off_is_told() {
    let mut d = session();
    d.send(Input::Mode(Mode::Plan));
    d.send(Input::Mode(Mode::Normal));
    d.user("Go on.");
    assert_eq!(notices(&d), [PLAN_MODE_ON, PLAN_MODE_OFF]);
}
