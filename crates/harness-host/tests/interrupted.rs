// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sessions a restart cut off (AGT-24): listed after `recover`, flagged
//! when it happened twice in a row, and told once when continued.

mod common_agents;

use common_agents::*;
use harness_core::*;
use harness_host::SessionFilter;
use harness_loop::notice::RESTARTED;

/// A session whose turn is held open by the model.
fn open_turn(b: &Bench) -> SessionId {
    let s = b.create();
    b.m.model.hang(Vec::new());
    b.send(&s, "Work on it.");
    b.m.advance(1_000);
    s
}

/// A new host over `b`'s store, recovered: how many sessions it loaded.
fn restart(b: &Bench) -> (Bench, u64) {
    let again = bench_on(&[], "", Some(&b.m));
    let n = again.m.block_on(again.m.host.recover()).unwrap();
    again.m.run();
    (again, n)
}

fn interrupted(b: &Bench) -> Vec<(SessionId, bool)> {
    let filter = SessionFilter {
        interrupted: true,
        ..SessionFilter::default()
    };
    let page =
        b.m.block_on(b.m.host.list_sessions(&b.app, filter))
            .unwrap();
    page.items.into_iter().map(|s| (s.id, s.repeated)).collect()
}

// T-AGT-24-1
#[test]
fn interrupted_sessions_are_listed_after_recover() {
    let b = bench(&[], "");
    let open: Vec<SessionId> = (0..3).map(|_| open_turn(&b)).collect();
    let done = b.create();
    b.m.model.text("Done.");
    b.send(&done, "Say done.");
    let (again, loaded) = restart(&b);
    // `recover` counts the sessions it loaded, the finished one too.
    assert_eq!(loaded, 4);
    let listed: Vec<SessionId> = interrupted(&again).into_iter().map(|(s, _)| s).collect();
    let newest_first: Vec<SessionId> = open.into_iter().rev().collect();
    assert_eq!(listed, newest_first);
}

// T-AGT-24-2
#[test]
fn repeated_flag_needs_two_interrupted_turns_in_a_row() {
    let b = bench(&[], "");
    let twice = open_turn(&b);
    let once = open_turn(&b);
    let (again, _) = restart(&b);
    again.m.model.hang(Vec::new());
    again
        .m
        .block_on(again.m.host.continue_reply(&again.app, &twice))
        .unwrap();
    again.m.run();
    let (last, _) = restart(&again);
    let mut got = interrupted(&last);
    got.sort();
    let mut want = vec![(twice, true), (once, false)];
    want.sort();
    assert_eq!(got, want);
}

// T-AGT-24-3
#[test]
fn continue_after_restart_adds_the_notice_once() {
    let b = bench(&[], "");
    let s = open_turn(&b);
    let (again, _) = restart(&b);
    let seen = again.m.model.seen().len();
    again.m.model.text("Going on.");
    again
        .m
        .block_on(again.m.host.continue_reply(&again.app, &s))
        .unwrap();
    again.m.run();
    let cause = again
        .m
        .log(&s)
        .into_iter()
        .rev()
        .find_map(|e| match e.event {
            Event::TurnStart(t) => Some(t.cause),
            _ => None,
        });
    assert_eq!(cause, Some(Cause::Continue));
    let requests = again.m.model.seen();
    let bytes = String::from_utf8(requests[seen].request.bytes()).unwrap();
    assert_eq!(bytes.matches(RESTARTED).count(), 1);
}

// A continue refused while the continued turn runs adds no second notice.
#[test]
fn a_refused_continue_adds_no_second_notice() {
    let b = bench(&[], "");
    let s = open_turn(&b);
    let (again, _) = restart(&b);
    let m = &again.m;
    m.model
        .calls(&[("ask_user", "{\"prompt\":\"Which one?\"}")]);
    m.block_on(m.host.continue_reply(&again.app, &s)).unwrap();
    m.run();
    let busy = m.block_on(m.host.continue_reply(&again.app, &s));
    assert!(busy.is_err(), "a turn is running");
    let seen = m.model.seen().len();
    m.model.text("The first, then.");
    let q = m.block_on(m.host.open_session(&again.app, &s)).unwrap();
    let q = q.questions[0].clone();
    let answer = harness_host::AnswerInput {
        selected: Vec::new(),
        text: Some("The first.".into()),
        skipped: false,
    };
    let t = Some(m.answer_action(&again.app, &s, &q));
    m.block_on(m.host.answer_question(&again.app, &s, &q, answer, t))
        .unwrap();
    m.run();
    let requests = m.model.seen();
    let bytes = String::from_utf8(requests[seen].request.bytes()).unwrap();
    assert_eq!(bytes.matches(RESTARTED).count(), 1);
}
