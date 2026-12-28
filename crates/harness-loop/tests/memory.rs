// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory block stays as it was placed: a save in a later turn adds
//! no block, so every request of the session reads the same block.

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
