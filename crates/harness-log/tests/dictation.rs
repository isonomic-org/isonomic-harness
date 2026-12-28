// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dictation fixtures from the log's side: what a clean-up request
//! holds, and what is left once the person removes a dictation's text.

use harness_core::capture::*;
use harness_core::*;
use harness_log::capture::{dictations, redaction};
use harness_log::*;
use harness_testkit::fixtures;

fn polish_fixture() -> Vec<SessionEvent> {
    fixtures::by_name("senses-dictation-polish")
        .expect("the fixture")
        .events
}

/// Every model request of a one-session log, by its step, as text.
fn requests(events: &[SessionEvent]) -> Vec<String> {
    let steps = events.iter().filter_map(|e| match (&e.event, &e.step) {
        (Event::StepStart(_), Some(step)) => Some(step),
        _ => None,
    });
    let text = |step| String::from_utf8(request_for(events, step).expect("derives").bytes());
    steps.map(|s| text(s).unwrap()).collect()
}

fn delivered_text(events: &[SessionEvent], capture: &str) -> String {
    let row = dictations(events)
        .into_iter()
        .find(|r| r.capture.as_str() == capture)
        .expect("the dictation");
    row.delivered.and_then(|d| d.text).unwrap_or_default()
}

/// T-DIC-27-3
#[test]
fn snippet_output_masked_from_model() {
    let events = polish_fixture();
    let (output, _) = fixtures::senses_dictation::REPLACEMENT
        .1
        .split_once('\n')
        .unwrap();
    let first = &requests(&events)[0];
    assert_eq!(first.matches("{{1}}").count(), 1, "{first}");
    assert!(!first.contains("Example Road"), "{first}");
    assert!(delivered_text(&events, "cap_0001").contains(output));
    // The replacement's output is in the text typed and nowhere else.
    for e in &events {
        let line = serde_json::to_string(e).unwrap();
        let typed = matches!(e.event, Event::CaptureDelivered(_));
        assert!(typed || !line.contains("Example Road"), "{line}");
    }
    // Each clean-up sees its own dictation only.
    let second = &requests(&events)[1];
    assert!(
        !second.contains("{{1}}") && second.contains("Secret plan"),
        "{second}"
    );
}

/// The log with `capture`'s text removed, as `redact_capture` leaves it:
/// `capture.redacted` appended, then the redaction written over it.
fn redacted(events: &[SessionEvent], capture: &CaptureId) -> Vec<SessionEvent> {
    let mut out = events.to_vec();
    let last = out.last().expect("events").clone();
    out.push(SessionEvent {
        seq: last.seq + 1,
        turn: None,
        step: None,
        event: Event::CaptureRedacted(CaptureRedacted {
            capture: capture.clone(),
        }),
        ..last
    });
    // Written over the stored events of the same seq, as the store does.
    for new in redaction(&out, capture) {
        let at = out.iter().position(|e| e.seq == new.seq).expect("stored");
        out[at] = new;
    }
    out
}

/// T-DIC-29-2
#[test]
fn redacted_capture_leaves_no_text() {
    let id = CaptureId::from("cap_0002");
    let events = redacted(&polish_fixture(), &id);
    let lines: String = events
        .iter()
        .map(|e| serde_json::to_string(e).unwrap())
        .collect();
    assert_eq!(lines.to_lowercase().matches("secret plan").count(), 0);
    for request in requests(&events) {
        assert!(!request.to_lowercase().contains("secret plan"), "{request}");
    }
    let row = dictations(&events).into_iter().find(|r| r.capture == id);
    let row = row.expect("still listed");
    assert!(row.redacted);
    assert_eq!(row.delivered.and_then(|d| d.text).as_deref(), Some(""));
    // The other dictation keeps its text.
    assert!(delivered_text(&events, "cap_0001").starts_with("Send it to"));
}
