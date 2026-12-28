// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Model tasks that end on cancel even when their stream never yields
//! again, task handles that go once their task is over, and a retry that
//! waits for its timer.

use crate::exec::lock;
use crate::*;
use harness_core::*;
use harness_log::ModelEvent;

fn rig() -> (MemoryHost, Caller, SessionId) {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    (m, a, s)
}

fn text(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

/// Handles of tasks not yet over.
fn running(m: &MemoryHost) -> usize {
    let st = lock(&m.host.0.state);
    st.handles.iter().filter(|h| !h.finished()).count()
}

fn last_end(m: &MemoryHost, s: &SessionId) -> Option<TurnEnd> {
    m.log(s).into_iter().rev().find_map(|e| match e.event {
        Event::TurnEnd(t) => Some(t),
        _ => None,
    })
}

#[test]
fn a_cancelled_stream_that_never_yields_again_is_given_up() {
    let (m, a, s) = rig();
    m.model
        .hang(vec![Ok(ModelEvent::Text("Let me think".into()))]);
    m.block_on(m.host.send(&a, &s, text("Think hard.")))
        .unwrap();
    m.run();
    assert_eq!(running(&m), 1, "the model task waits on its stream");
    m.block_on(m.host.cancel(&a, &s)).unwrap();
    m.run();
    assert_eq!(last_end(&m, &s).unwrap().stop, TurnStop::Cancelled);
    assert_eq!(running(&m), 0, "the model task ended on cancel");
    // Its handle goes when the next task's comes, and the session goes on.
    m.model.text("Here.");
    m.block_on(m.host.send(&a, &s, text("Again?"))).unwrap();
    m.run();
    assert_eq!(last_end(&m, &s).unwrap().stop, TurnStop::Done);
    // What is left: this turn's last tasks, its reply and its title.
    assert!(lock(&m.host.0.state).handles.len() <= 2);
}

#[test]
fn a_stream_the_watchdog_gives_up_on_ends_its_task() {
    let (m, a, s) = rig();
    m.model.hang(Vec::new());
    m.model.text("Fine.");
    m.block_on(m.host.send(&a, &s, text("Hang."))).unwrap();
    m.run();
    assert_eq!(running(&m), 1);
    // The request goes silent past the preset's hang time: it is
    // cancelled and tried again, and the silent task is over.
    m.advance(5_000);
    m.advance(10_000);
    // The retry waits for its time.
    m.advance(500);
    let timed_out = m.log(&s).iter().any(|e| match &e.event {
        Event::Attempt(t) => t.error.as_ref().is_some_and(|e| e.code == "model.timeout"),
        _ => false,
    });
    assert!(timed_out);
    assert_eq!(last_end(&m, &s).unwrap().stop, TurnStop::Done);
    assert_eq!(running(&m), 0);
}

#[test]
fn handles_do_not_grow_over_many_turns() {
    let (m, a, s) = rig();
    // No watchdog pass runs: the clock does not move.
    for n in 0..40 {
        m.model.calls(&[("now", "{}")]);
        m.model.text("Done.");
        m.block_on(m.host.send(&a, &s, text(&format!("Turn {n}"))))
            .unwrap();
        m.run();
        let log = m.log(&s);
        let ends = log.iter().filter(|e| matches!(e.event, Event::TurnEnd(_)));
        assert_eq!(ends.count(), n + 1);
        assert!(lock(&m.host.0.state).handles.len() <= 2, "turn {n}");
    }
    assert_eq!(running(&m), 0);
}

#[test]
fn a_retry_waits_for_its_timer_then_asks_again() {
    let (m, a, s) = rig();
    let busy = ErrorInfo::transient("model.overloaded", "Busy.").retry_after(300);
    m.model.push(vec![Err(busy)]);
    m.model.text("Here.");
    m.block_on(m.host.send(&a, &s, text("Hi."))).unwrap();
    m.run();
    let attempts = |m: &MemoryHost| {
        let log = m.log(&s);
        let n = log.iter().filter(|e| matches!(e.event, Event::Attempt(_)));
        n.count()
    };
    assert_eq!(attempts(&m), 1);
    // Sooner than the watchdog's pass: only the timer can tick the loop.
    m.advance(299);
    assert!(last_end(&m, &s).is_none(), "the retry waits");
    m.advance(1);
    assert_eq!(last_end(&m, &s).unwrap().stop, TurnStop::Done);
    assert!(lock(&m.host.0.state).wakes.is_empty());
}
