// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The computer kit within a turn: a cancel ends a wait and withdraws a
//! waiting action, the turn's action limit, the latch after the person
//! takes over, and no input without a verified allow.

mod computer_bench;

use computer_bench::*;
use harness_core::kits::computer_errors::{INTERRUPTED, TOO_MANY};
use harness_core::*;
use harness_host::*;

const CLICK: &str = r#"{"action":"click","ref":"e1"}"#;

fn read_then(b: &Bench, s: &SessionId, calls: &[(&str, &str)]) {
    b.m.model.calls(&[("screen_read", "{}")]);
    for c in calls {
        b.m.model.calls(&[*c]);
    }
    b.m.model.text("Done.");
    b.say(s);
}

// T-CMP-25-3
#[test]
fn cancel_ends_a_running_wait() {
    let b = bench_with(scene().hold_waits(), Default::default(), None);
    let s = b.create("pc");
    let wait = r#"{"text":"Sent","seconds":30}"#;
    b.call(&s, "screen_wait", wait);
    b.m.advance(2_000);
    let at = b.m.clock.now_ms();
    b.m.block_on(b.m.host.cancel(&b.a, &s)).unwrap();
    b.m.run();
    let r = b.results(&s).pop().expect("the wait ended");
    assert_eq!(r.outcome, ToolOutcome::Cancelled);
    let ended = b.m.log(&s).into_iter().rev().find_map(|e| match e.event {
        Event::ToolResult(_) => Some(e.at),
        _ => None,
    });
    assert!(ended.unwrap() - at <= 100);
    assert_eq!(b.desk.cancelled_waits(), 1);
}

// T-CMP-26-3
#[test]
fn thirty_first_action_is_too_many() {
    let b = bench();
    let s = b.create("pc");
    // Four inputs in turn: the same call five times in a row is refused.
    let inputs = [
        CLICK,
        r#"{"action":"right_click","ref":"e1"}"#,
        r#"{"action":"middle_click","ref":"e1"}"#,
        r#"{"action":"click","ref":"e2"}"#,
    ];
    let mut calls: Vec<(&str, &str)> = (0..28).map(|i| ("screen_act", inputs[i % 4])).collect();
    calls.push(("screen_steps", r#"{"steps":"click e1\nclick e1"}"#));
    calls.push(("screen_act", CLICK));
    read_then(&b, &s, &calls);
    for _ in 0..29 {
        b.allow(&s);
    }
    assert_eq!(b.desk.sent().len(), 30);
    assert_eq!(b.asked(&s).len(), 29, "the last call asked nothing");
    assert_eq!(b.last_code(&s).as_deref(), Some(TOO_MANY));
}

/// A small generator, the same for every run.
struct Seeded(u64);

impl Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) % n
    }
}

// T-CMP-26-4
#[test]
fn no_action_without_a_verified_allow() {
    let mut rng = Seeded(11);
    for _ in 0..300 {
        let b = bench();
        let s = b.create("pc");
        let mut verified = 0;
        for _ in 0..rng.below(40) + 1 {
            let pending = b.asked(&s).pop().map(|r| r.approval);
            let input = |t: &str| Input {
                content: vec![Block::text(t)],
                client_ref: None,
                user_action: None,
                screen: false,
            };
            match rng.below(7) {
                0 => b.m.model.calls(&[("screen_read", "{}")]),
                1 => b.m.model.calls(&[("screen_act", CLICK)]),
                2 => {
                    b.m.model
                        .calls(&[("screen_steps", r#"{"steps":"click e1"}"#)])
                }
                3 | 4 => {
                    let Some(id) = pending else { continue };
                    let token = (rng.below(2) == 0).then(|| b.m.user_action(&b.shell, &s, &id));
                    let with = token.is_some();
                    let d = b.m.host.decide_approval(
                        &b.shell,
                        &s,
                        &id,
                        DecisionInput::Allow,
                        None,
                        token,
                    );
                    if b.m.block_on(d).is_ok() && with {
                        verified += 1;
                    }
                }
                5 => {
                    let Some(id) = pending else { continue };
                    let d = b.m.host.decide_approval(
                        &b.shell,
                        &s,
                        &id,
                        DecisionInput::Deny,
                        None,
                        None,
                    );
                    let _ = b.m.block_on(d);
                }
                _ => {
                    let _ = b.m.block_on(b.m.host.cancel(&b.a, &s));
                }
            }
            let _ = b.m.block_on(b.m.host.send(&b.a, &s, input("Go on.")));
            b.m.run();
            assert!(b.desk.sent().len() <= verified, "sent without an allow");
        }
    }
}

// T-CMP-28-1
#[test]
fn interruption_latches_actions_for_the_turn() {
    let b = bench_with(scene().interrupt_at(1), Default::default(), None);
    let s = b.create("pc");
    read_then(
        &b,
        &s,
        &[
            ("screen_act", CLICK),
            ("screen_act", CLICK),
            ("screen_read", "{}"),
        ],
    );
    b.allow(&s);
    let results = b.results(&s);
    assert_eq!(results.len(), 4);
    let code = |i: usize| results[i].error.as_ref().map(|e| e.code.clone());
    assert_eq!(code(1).as_deref(), Some(INTERRUPTED));
    assert_eq!(code(2).as_deref(), Some(INTERRUPTED));
    assert_eq!(code(3), None, "reading runs");
    assert_eq!(b.asked(&s).len(), 1, "the latched call asked nothing");
    assert!(b.desk.sent().is_empty());
}

// T-CMP-28-3
#[test]
fn latch_clears_on_next_user_message() {
    let b = bench_with(scene().interrupt_at(1), Default::default(), None);
    let s = b.create("pc");
    read_then(&b, &s, &[("screen_act", CLICK), ("screen_act", CLICK)]);
    b.allow(&s);
    assert_eq!(b.asked(&s).len(), 1);
    read_then(&b, &s, &[("screen_act", CLICK)]);
    assert_eq!(b.asked(&s).len(), 2, "the new turn asks again");
    b.allow(&s);
    assert_eq!(b.desk.sent().len(), 1);
}

// T-CMP-28-4
#[test]
fn cancel_withdraws_a_waiting_action() {
    let b = bench();
    let s = b.create("pc");
    read_then(&b, &s, &[("screen_act", CLICK)]);
    assert_eq!(b.asked(&s).len(), 1);
    b.m.block_on(b.m.host.cancel(&b.a, &s)).unwrap();
    b.m.run();
    let r = b.results(&s).pop().unwrap();
    assert_eq!(r.outcome, ToolOutcome::Cancelled);
    assert_eq!(b.desk.calls("act"), 0);
    assert!(b.desk.sent().is_empty());
    let id = b.asked(&s).pop().unwrap().approval;
    let t = b.m.user_action(&b.shell, &s, &id);
    let late =
        b.m.host
            .decide_approval(&b.shell, &s, &id, DecisionInput::Allow, None, Some(t));
    assert!(b.m.block_on(late).is_err(), "the card is withdrawn");
    assert!(b.desk.sent().is_empty());
}

// T-CMP-27-3
#[test]
fn flags_and_tag_derived_on_resume() {
    let b = bench();
    let s = b.create("pc");
    b.call(&s, "screen_read", "{}");
    let again = b.restarted();
    again
        .m
        .block_on(again.m.host.open_session(&again.a, &s))
        .unwrap();
    again.call(&s, "screen_act", r#"{"action":"focus","text":"Mail"}"#);
    let card = again.asked(&s).pop().expect("the action asks");
    assert_eq!(
        card.rule,
        ApprovalRule::ThreeFlag,
        "both flags from the log"
    );
    let seen = again.m.model.requests.lock().unwrap().clone();
    let first = seen.first().expect("a request after the restart");
    assert!(first.privacy.contains(&PrivacyTag::ContainsScreen));
}
