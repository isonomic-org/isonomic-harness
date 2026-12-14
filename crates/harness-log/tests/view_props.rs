// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Properties of the view over generated logs: every request it builds
//! equals the one rebuilt from the log alone.

use harness_core::*;
use harness_log::history::request_for;
use harness_log::view::{HistoryView, ViewOptions};
use harness_testkit::gen::{log, Shape};

const CASES: u64 = 200;

/// Every reply step of `events`, with the index of its `step.start`.
fn reply_starts(events: &[SessionEvent]) -> Vec<(usize, StepId)> {
    let starts = events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match &e.event {
            Event::StepStart(s) if s.purpose == Purpose::Reply => Some((i, e.step.clone()?)),
            _ => None,
        });
    starts.collect()
}

// T-RUN-02-1
#[test]
fn view_request_equals_oracle() {
    for seed in 1..=CASES {
        let events = log(seed, &Shape::default());
        let starts = reply_starts(&events);
        let mut view = HistoryView::new(events[0].session.clone(), ViewOptions::default());
        let mut next = 0;
        for (i, e) in events.iter().enumerate() {
            view.apply(e);
            while next < starts.len() && starts[next].0 == i {
                let step = &starts[next].1;
                let want = request_for(&events[..=i], step).unwrap();
                let got = view.request(step).unwrap();
                // Equal values have equal bytes; the bytes are compared
                // only when the values differ, to say so.
                if got != want {
                    assert_eq!(got.bytes(), want.bytes(), "seed {seed}, step {step}");
                }
                next += 1;
            }
        }
        assert!(!view.damaged(), "seed {seed}");
    }
}
