// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pictures and documents fixtures: their requests rebuild from the
//! log alone, with no blob store, and hold no pixels.

use harness_core::*;
use harness_testkit::fixtures;

/// Every model request of a fixture's one session, rebuilt from its log,
/// as JSON text.
fn requests(events: &[SessionEvent]) -> Vec<String> {
    let steps = events.iter().filter_map(|e| match e.event {
        Event::StepStart(_) => e.step.clone(),
        _ => None,
    });
    steps
        .map(|s| {
            let r = harness_log::history::request_for(events, &s).expect("the request rebuilds");
            serde_json::to_string(&r).unwrap()
        })
        .collect()
}

/// The longest run of characters a base64 text is made of.
fn longest_base64_run(text: &str) -> usize {
    let b64 = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=');
    let mut best = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if b64(c) { run + 1 } else { 0 };
        best = best.max(run);
    }
    best
}

// T-KIT-02-3
#[test]
fn image_attachment_replays_without_pixels() {
    let f = fixtures::media_attach_image();
    let all = requests(&f.events);
    assert_eq!(all.len(), 1);
    assert!(all[0].contains("[image receipt.png 1200x1600; text: TOTAL 42.10]"));
    assert!(!all[0].contains("\"type\":\"image\""));
    assert!(longest_base64_run(&all[0]) <= 64);
    for e in &f.events {
        let line = serde_json::to_string(e).unwrap();
        assert!(longest_base64_run(&line) <= 64, "{line}");
    }
}

// T-KIT-10-4: the requests rebuild from the log; no blob is read, and no
// request names one.
#[test]
fn artifact_session_replays_from_the_log() {
    let f = fixtures::documents_artifact();
    let all = requests(&f.events);
    assert_eq!(all.len(), 4);
    let last = all.last().unwrap();
    assert!(last.contains("Saved art_0001 version 1 (3 bytes)"));
    assert!(last.contains("Saved art_0001 version 2 (3 bytes)"));
    assert!(all.iter().all(|r| !r.contains("blb_")));
    let ops: Vec<String> = (f.events.iter())
        .filter_map(|e| match &e.event {
            Event::Artifact(a) => Some(format!("{:?} {}", a.op, a.version)),
            _ => None,
        })
        .collect();
    assert_eq!(ops, ["Create 1", "Update 2"]);
}
