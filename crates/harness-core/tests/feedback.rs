// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `feedback` events: what holds now, and their place in the schema.

use harness_core::feedback::current_feedback;
use harness_core::Revised;
use harness_core::*;

fn event(seq: Seq, f: Feedback) -> SessionEvent {
    SessionEvent {
        session: SessionId::from("ses_1"),
        seq,
        at: 1,
        turn: None,
        step: None,
        event: Event::Feedback(f),
    }
}

fn rated(message: Seq, rating: Option<Rating>, note: Option<&str>) -> Feedback {
    Feedback {
        message: Some(message),
        rating,
        note: note.map(str::to_owned),
        category: None,
    }
}

// T-KIT-26-1
#[test]
fn latest_feedback_wins_per_message() {
    let remark = Feedback {
        message: None,
        rating: None,
        note: Some("slow today".into()),
        category: None,
    };
    let events = [
        event(10, rated(4, Some(Rating::Positive), None)),
        event(11, rated(4, Some(Rating::Negative), None)),
        event(12, remark),
    ];
    let now = current_feedback(&events);
    assert_eq!(now.messages.len(), 1);
    assert_eq!(now.messages[&4].rating, Some(Rating::Negative));
    let note = now.session.and_then(|s| s.note);
    assert_eq!(note.as_deref(), Some("slow today"));
}

#[test]
fn a_later_event_without_a_rating_clears_it() {
    let events = [
        event(10, rated(4, Some(Rating::Positive), None)),
        event(11, rated(4, None, Some("on second thought"))),
    ];
    let now = current_feedback(&events);
    assert_eq!(now.messages[&4].rating, None);
}

#[test]
fn feedback_round_trips_and_is_revision_eleven() {
    let e = event(10, rated(4, Some(Rating::Positive), Some("good")));
    let json = serde_json::to_string(&e).unwrap();
    assert!(json.contains(r#""type":"feedback""#), "{json}");
    assert!(json.contains(r#""rating":"positive""#), "{json}");
    let back: SessionEvent = serde_json::from_str(&json).unwrap();
    assert_eq!(back, e);
    assert!(EVENT_TYPES.contains(&"feedback"));
    assert_eq!(e.event.revision(), 11);
}
