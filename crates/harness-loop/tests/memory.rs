// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory block stays as it was placed: a save in a later turn adds
//! no block, so every request of the session reads the same block; and
//! a long session gets no reminder of its memory.

use harness_core::*;
use harness_log::{request_for, Part};
use harness_testkit::fixtures;

// T-MEM-07-3
#[test]
fn write_in_session_does_not_change_block() {
    let all = fixtures::by_name("memory-context")
        .expect("a fixture")
        .events;
    let last = all.last().expect("events").session.clone();
    let events: Vec<SessionEvent> = all.into_iter().filter(|e| e.session == last).collect();
    // The first reply step of each turn.
    let mut steps = Vec::new();
    let mut turn = None;
    for e in &events {
        if let Event::StepStart(s) = &e.event {
            if s.purpose == Purpose::Reply && e.turn != turn {
                turn = e.turn.clone();
                steps.push(e.step.clone().expect("a step id"));
            }
        }
    }
    assert_eq!(steps.len(), 3);
    // The first message, with the context and the block, of each request.
    let lead: Vec<Vec<Part>> = steps
        .iter()
        .map(|s| request_for(&events, s).unwrap().messages[0].content.clone())
        .collect();
    assert!(lead[0].iter().any(|p| matches!(p, Part::MemoryRef { .. })));
    assert_eq!(lead[0], lead[1]);
    assert_eq!(lead[1], lead[2]);
    // One context record holds the block; the save wrote none.
    let blocks = events.iter().filter(|e| match &e.event {
        Event::System(s) => s.origin == SystemOrigin::Context && !s.memory.is_empty(),
        _ => false,
    });
    assert_eq!(blocks.count(), 1);
    assert!(events.iter().any(|e| matches!(e.event, Event::Memory(_))));
}

// T-MEM-14-1
#[test]
fn no_memory_reminder_in_a_long_session() {
    use harness_testkit::Recorder;
    let fixture = fixtures::by_name("memory-context")
        .expect("a fixture")
        .events;
    let start = fixture.iter().rev().find_map(|e| match &e.event {
        Event::SessionStart(s) => Some(s.clone()),
        _ => None,
    });
    let block = fixture.iter().find_map(|e| match &e.event {
        Event::System(s) if !s.memory.is_empty() => Some(s.clone()),
        _ => None,
    });
    let (start, block) = (start.expect("a start"), block.expect("a block"));
    let mut r = Recorder::new();
    let mut s = r.session(start, "local:small");
    r.preset_prompt(&mut s, "You are a helpful assistant.");
    let mut said = Vec::new();
    for n in 1..=25 {
        r.advance(1_000);
        r.turn(&mut s, Cause::User, None);
        let words = format!("Message {n}.");
        r.user(&mut s, &words);
        said.push(words);
        r.context(&mut s, None);
        if let Some(Event::System(sys)) = r.events.last_mut().map(|e| &mut e.event) {
            sys.memory_policy = Some(MemoryPolicy::Used);
            if n == 1 {
                sys.memory = block.memory.clone();
                sys.memory_layout = block.memory_layout.clone();
            }
        }
        r.step(&mut s, Purpose::Reply, None);
        if let Some(Event::StepStart(ss)) = r.events.last_mut().map(|e| &mut e.event) {
            ss.memory_policy = Some(MemoryPolicy::Used);
        }
        let reply = format!("Reply {n}.");
        r.reply(&mut s, vec![Block::text(&reply)], StopReason::End, None);
        said.push(reply);
        r.end_step(&mut s, StepOutcome::Complete);
        r.end_turn(&mut s, TurnStop::Done, None);
    }
    let events = r.finish();
    let contexts: Vec<&str> = events
        .iter()
        .filter_map(|e| match &e.event {
            Event::System(x) if x.origin == SystemOrigin::Context => Some(x.text.as_str()),
            _ => None,
        })
        .collect();
    let steps = events.iter().filter_map(|e| match &e.event {
        Event::StepStart(_) => e.step.clone(),
        _ => None,
    });
    let mut built = 0;
    for step in steps {
        let req = request_for(&events, &step).expect("every request is rebuilt");
        built += 1;
        // Each earlier turn is one message of the person and one reply.
        assert_eq!(req.messages.len(), 2 * built - 1);
        // After the first message, every text is the person's, a reply's
        // or a context record's: nothing the harness added.
        for m in req.messages.iter().skip(1) {
            for p in &m.content {
                if let Part::Text { text } = p {
                    let known = text
                        .split("\n\n")
                        .all(|t| said.iter().any(|w| w == t) || contexts.contains(&t));
                    assert!(known, "an added text: {text:?}");
                }
            }
        }
    }
    assert_eq!(built, 25);
}
