// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The view against the log walk on every recorded fixture: the request
//! of every step, built from a view that took the events one by one,
//! equals the one rebuilt from the log alone.

use harness_core::*;
use harness_log::history::{request_for, resolve_fork};
use harness_log::view::{HistoryView, ViewOptions};
use std::collections::BTreeMap;

/// Every session of a fixture, resolved (a fork carries its parent's
/// prefix).
fn sessions(events: &[SessionEvent]) -> Vec<(SessionId, Vec<SessionEvent>)> {
    let mut own: BTreeMap<SessionId, Vec<SessionEvent>> = BTreeMap::new();
    for e in events {
        own.entry(e.session.clone()).or_default().push(e.clone());
    }
    fn resolve(
        own: &BTreeMap<SessionId, Vec<SessionEvent>>,
        evs: &[SessionEvent],
    ) -> Vec<SessionEvent> {
        let parent = evs.iter().find_map(|e| match &e.event {
            Event::Forked(f) => Some(f.from.clone()),
            _ => None,
        });
        match parent.and_then(|p| own.get(&p)) {
            Some(p) => resolve_fork(&resolve(own, p), evs).expect("fork point"),
            None => evs.to_vec(),
        }
    }
    own.iter()
        .map(|(id, evs)| (id.clone(), resolve(&own, evs)))
        .collect()
}

// T-RUN-02-2
#[test]
fn view_oracle_all_fixtures() {
    let mut checked = 0;
    for f in harness_testkit::fixtures::all() {
        for (id, events) in sessions(&f.events) {
            let mut view = HistoryView::new(id.clone(), ViewOptions::default());
            for (i, e) in events.iter().enumerate() {
                view.apply(e);
                let (Event::StepStart(_), Some(step)) = (&e.event, &e.step) else {
                    continue;
                };
                if e.session != id {
                    continue;
                }
                let want = request_for(&events[..=i], step).unwrap();
                let got = view.request(step).unwrap();
                // Equal values have equal bytes; the bytes are compared
                // only when the values differ, to say so.
                if got != want {
                    assert_eq!(got.bytes(), want.bytes(), "{}: step {step}", f.name);
                }
                checked += 1;
            }
            assert!(!view.damaged(), "{}: {id}", f.name);
        }
    }
    assert!(checked > 100, "{checked} steps checked");
}

// T-RUN-05-4
#[test]
fn anchored_estimate_from_log_equals_view() {
    let mut checked = 0;
    for f in harness_testkit::fixtures::all() {
        for (id, events) in sessions(&f.events) {
            // A view built from the log costs the whole log: on the
            // longest fixture every fortieth step is checked.
            let every = if events.len() > 2_000 { 40 } else { 1 };
            let mut view = HistoryView::new(id.clone(), ViewOptions::default());
            let mut n = 0;
            for (i, e) in events.iter().enumerate() {
                if let (Event::StepStart(s), Some(turn)) = (&e.event, &e.turn) {
                    n += 1;
                    if e.session == id && n % every == 0 {
                        let built = HistoryView::from_log(&events[..i], ViewOptions::default());
                        let built = built.unwrap();
                        let want = built.estimate(turn, s);
                        assert_eq!(view.estimate(turn, s), want, "{}: seq {}", f.name, e.seq);
                        assert_eq!(view.anchor(), built.anchor(), "{}: seq {}", f.name, e.seq);
                        checked += 1;
                    }
                }
                view.apply(e);
            }
        }
    }
    assert!(checked > 100, "{checked} steps checked");
}
