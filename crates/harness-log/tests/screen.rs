// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen in a request rebuilt from the log: the part from the
//! context record's text, the screen tag from the history, and a rewind
//! that leaves the screen behind.

use harness_core::screen::{has_screen_text, last_screen_hash};
use harness_core::*;
use harness_log::{request_for, resolve_fork, ModelRequest};
use harness_testkit::fixtures;

fn requests(events: &[SessionEvent]) -> Vec<ModelRequest> {
    let steps = events.iter().filter_map(|e| match &e.event {
        Event::StepStart(_) => e.step.as_ref(),
        _ => None,
    });
    steps.map(|s| request_for(events, s).unwrap()).collect()
}

fn text(r: &ModelRequest) -> String {
    format!("{:?}", r.messages)
}

/// The events with every context record's screen note taken out.
fn unscreened(events: &[SessionEvent]) -> Vec<SessionEvent> {
    let mut out = events.to_vec();
    for e in &mut out {
        if let Event::System(s) = &mut e.event {
            if let Some(c) = s.context.as_mut() {
                c.screen = None;
            }
        }
    }
    out
}

#[test]
fn senses_glance_fixture_rebuilds_requests() {
    // T-LIV-03-4
    let events = fixtures::senses_glance().events;
    let all = requests(&events);
    assert_eq!(all.len(), 4);
    assert!(text(&all[0]).contains(r#"App: \"Editor\". Window:"#));
    assert!(text(&all[0]).contains("(cut: 12 of 40 lines shown)"));
    assert!(text(&all[1]).contains("Unchanged since the last message."));
    assert!(text(&all[3]).contains("The screen could not be read: timed out."));
    for e in &events {
        if let Event::System(s) = &e.event {
            let note = s.context.as_ref().and_then(|c| c.screen.as_ref());
            assert!(
                note.is_none_or(|n| n.text.is_empty()),
                "the record keeps no text"
            );
        }
    }
    let watch = events.iter().find_map(|e| match &e.event {
        Event::CaptureEnd(c) => c.glances,
        _ => None,
    });
    assert_eq!(watch, Some(5));
}

#[test]
fn contains_screen_tag_is_derived_from_history() {
    // T-LIV-04-1
    let events = fixtures::senses_glance().events;
    for r in requests(&events) {
        assert!(r.privacy.contains(&PrivacyTag::ContainsScreen));
    }
    // The tag comes from the record, not from the text.
    for r in requests(&unscreened(&events)) {
        assert!(!r.privacy.contains(&PrivacyTag::ContainsScreen));
    }
}

#[test]
fn rewind_removes_the_screen_part() {
    // T-LIV-31-3
    let parent = fixtures::senses_glance().events;
    let first = parent
        .iter()
        .position(|e| matches!(e.event, Event::TurnStart(_)))
        .unwrap();
    let fork = |at: Seq| {
        let mut child = parent[..1].to_vec();
        child[0].session = SessionId::from("ses_rewound");
        let forked = Forked {
            from: parent[0].session.clone(),
            at_seq: at,
            after_turn: None,
            reason: ForkReason::Rewind,
        };
        let mut e = child[0].clone();
        e.seq = 2;
        e.event = Event::Forked(forked);
        child.push(e);
        resolve_fork(&parent, &child).unwrap()
    };
    let before = fork(parent[first - 1].seq);
    assert!(!has_screen_text(&before));
    assert_eq!(last_screen_hash(&before), None);
    let second = parent
        .iter()
        .filter(|e| matches!(e.event, Event::TurnStart(_)))
        .nth(1)
        .unwrap();
    let after = fork(second.seq - 1);
    assert!(has_screen_text(&after));
}
