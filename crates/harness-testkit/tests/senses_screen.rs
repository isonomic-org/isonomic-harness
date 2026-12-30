// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The computer kit's fixtures: every request rebuilt from the log, with
//! image parts only where the step says the model reads them, and the
//! screen tag on every request after a screen read.

use harness_core::*;
use harness_log::history::request_for;
use harness_log::{check_request, ModelRequest, Part};
use harness_testkit::fixtures::{senses_picture, senses_picture_vision, senses_screen};

/// Image parts of a request, inside tool results too.
fn images(r: &ModelRequest) -> usize {
    fn n(parts: &[Part]) -> usize {
        let one = |p: &Part| match p {
            Part::Image { .. } => 1,
            Part::ToolResult { content, .. } => n(content),
            _ => 0,
        };
        parts.iter().map(one).sum()
    }
    r.messages.iter().map(|m| n(&m.content)).sum()
}

/// Each reply step's request, rebuilt from the log up to its start.
fn requests(events: &[SessionEvent]) -> Vec<(bool, ModelRequest)> {
    let starts = events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match &e.event {
            Event::StepStart(s) if s.purpose == Purpose::Reply => {
                Some((i, s.vision, e.step.clone()?))
            }
            _ => None,
        });
    let rebuilt = starts.map(|(i, vision, step)| {
        let req = request_for(&events[..=i], &step).unwrap();
        assert_eq!(check_request(&req, false), Vec::<String>::new());
        (vision, req)
    });
    rebuilt.collect()
}

// T-CMP-12-3
#[test]
fn senses_picture_fixture_rebuilds_requests() {
    let plain = requests(&senses_picture().events);
    let vision = requests(&senses_picture_vision().events);
    assert_eq!(plain.len(), vision.len());
    assert!(plain.iter().all(|(on, r)| !on && images(r) == 0));
    assert!(vision.iter().all(|(on, _)| *on));
    let counts: Vec<usize> = vision.iter().map(|(_, r)| images(r)).collect();
    assert_eq!(counts, [0, 0, 1, 2, 2, 2, 2], "the newest two at most");
    // Without images the two sessions send the same text.
    for ((_, a), (_, b)) in plain.iter().zip(&vision) {
        let text = |r: &ModelRequest| {
            let mut r = r.clone();
            r.messages.iter_mut().for_each(|m| {
                m.content.retain(|p| !matches!(p, Part::Image { .. }));
                for p in &mut m.content {
                    if let Part::ToolResult { content, .. } = p {
                        content.retain(|p| !matches!(p, Part::Image { .. }));
                    }
                }
            });
            r.bytes()
        };
        assert_eq!(text(a), text(b));
    }
}

#[test]
fn every_request_after_a_screen_read_is_tagged() {
    let all = requests(&senses_screen().events);
    let tagged = |r: &ModelRequest| r.privacy.contains(&PrivacyTag::ContainsScreen);
    assert!(!tagged(&all[0].1), "nothing was read yet");
    assert!(all[1..].iter().all(|(_, r)| tagged(r)));
}
