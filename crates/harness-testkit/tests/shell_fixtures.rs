// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell fixtures: what the model requests rebuilt from their logs
//! carry about processes, and what they never carry.

use harness_core::*;
use harness_log::history::request_for;
use harness_testkit::fixtures;

/// The text of every model request of a fixture, in step order.
fn requests(events: &[SessionEvent]) -> Vec<String> {
    let steps = events.iter().filter_map(|e| match e.event {
        Event::StepStart(_) => e.step.clone(),
        _ => None,
    });
    steps
        .map(|s| request_for(events, &s).expect("the request rebuilds"))
        .map(|r| String::from_utf8(r.bytes()).expect("requests are text"))
        .collect()
}

// T-SHL-01-4
#[test]
fn the_shell_input_fixture_carries_its_notices_and_no_typed_text() {
    let f = fixtures::by_name("kits-shell-input").expect("the fixture");
    let all = requests(&f.events);
    let shell = "Commands run with sh on Linux, each in a fresh shell. Use the path field, not cd. Quote names with spaces.";
    assert!(all.iter().all(|r| r.contains(shell)));
    let ended = "[Process p2 ended with exit code 1. Read its output with process_read.]";
    let first = all
        .iter()
        .position(|r| r.contains(ended))
        .expect("the notice");
    assert!(
        all[first..].iter().all(|r| r.contains(ended)),
        "kept in history"
    );
    assert!(all[..first].iter().all(|r| !r.contains(ended)));
    let last = all.last().unwrap();
    assert!(last.contains("p3"), "the stop is told");
    assert_eq!(
        last.matches("p3 was stopped").count() + last.matches("stopped p3").count(),
        1,
        "{last}"
    );
    for r in &all {
        assert!(!r.contains("\"chars\""), "the typed length is no line");
    }
}

#[test]
fn the_shell_fixtures_name_process_events_only_in_the_new_one() {
    for f in fixtures::all() {
        let has = f.events.iter().any(|e| {
            matches!(
                e.event,
                Event::ProcessEnded(_) | Event::ProcessStopped(_) | Event::ProcessTyped(_)
            )
        });
        assert_eq!(has, f.name == "kits-shell-input", "{}", f.name);
    }
}
