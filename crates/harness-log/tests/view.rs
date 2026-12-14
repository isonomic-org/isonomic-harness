// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The view: built event by event or from the log, the same history.

use harness_core::*;
use harness_log::view::{HistoryView, ViewOptions};
use harness_testkit::gen::{log, Shape};

fn steps(events: &[SessionEvent]) -> Vec<StepId> {
    let ids = events.iter().filter_map(|e| match &e.event {
        Event::StepStart(_) => e.step.clone(),
        _ => None,
    });
    ids.collect()
}

// T-RUN-02-3
#[test]
fn view_apply_matches_from_log() {
    let shape = Shape {
        turns: 4,
        ..Shape::default()
    };
    let mut seed = 1;
    let events = loop {
        let events = log(seed, &shape);
        if events.len() >= 30 {
            break events[..30].to_vec();
        }
        seed += 1;
    };
    let mut applied = HistoryView::new(events[0].session.clone(), ViewOptions::default());
    for e in &events {
        applied.apply(e);
    }
    let mut built = HistoryView::from_log(&events, ViewOptions::default()).unwrap();
    assert_eq!(applied.system(), built.system());
    assert_eq!(applied.tools(), built.tools());
    assert!(!applied.system().is_empty());
    for step in steps(&events) {
        let a = applied.request(&step).unwrap();
        let b = built.request(&step).unwrap();
        assert_eq!(a.bytes(), b.bytes(), "step {step}");
    }
}
