// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Capture events are never part of what a model reads.

use harness_core::{Event, SessionEvent};
use harness_log::{request_for, ModelRequest};
use harness_testkit::fixtures;

fn is_capture(e: &SessionEvent) -> bool {
    matches!(
        e.event,
        Event::CaptureStart(_)
            | Event::Transcript(_)
            | Event::CaptureEnd(_)
            | Event::CaptureDelivered(_)
    )
}

fn all_requests(events: &[SessionEvent]) -> Vec<ModelRequest> {
    let steps = events.iter().filter_map(|e| match &e.event {
        Event::StepStart(_) => e.step.as_ref(),
        _ => None,
    });
    steps.map(|s| request_for(events, s).unwrap()).collect()
}

#[test]
fn no_request_changes_when_the_captures_are_taken_out() {
    let events = fixtures::dictation().events;
    let without: Vec<SessionEvent> = events.iter().filter(|e| !is_capture(e)).cloned().collect();
    assert!(events.len() > without.len() + 10);
    let requests = all_requests(&events);
    assert_eq!(requests.len(), 2);
    assert_eq!(requests, all_requests(&without));
}
