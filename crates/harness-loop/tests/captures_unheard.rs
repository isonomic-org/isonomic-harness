// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What was said while a meeting was paused, or after it was stopped, is
//! never written: not in the log, and so in no request.

mod common;
use common::captures::*;
use common::*;
use harness_core::capture::*;
use harness_core::*;
use harness_loop::*;
use harness_senses::transcript::Source;
use harness_senses::EndReason;

fn lines(events: &[SessionEvent]) -> Vec<String> {
    let line = |e: &SessionEvent| match &e.event {
        Event::Transcript(t) => Some(t.text.clone()),
        _ => None,
    };
    events.iter().filter_map(line).collect()
}

fn requested(d: &Driver) -> String {
    serde_json::to_string(&d.requests).unwrap()
}

#[test]
fn speech_inside_a_pause_is_never_written() {
    let mut d = Driver::new(Vec::new());
    let (id, started) = meeting(&mut d, vec![CaptureSource::Mic], Opened::default());
    heard(
        &mut d,
        &id,
        final_of(Source::Mic, (0, 2_000), "Before the pause."),
    );
    at(&mut d, started + 5_100);
    pause(&mut d, &id, Some(started + 10_000_000));
    // Decoded while paused: begun before the pause, it is kept.
    heard(
        &mut d,
        &id,
        final_of(Source::Mic, (4_000, 5_500), "Just before."),
    );
    // Said inside the pause, while it runs and after it ended.
    heard(
        &mut d,
        &id,
        final_of(Source::Mic, (30_000, 32_000), "Private words."),
    );
    at(&mut d, started + 90_100);
    pause(&mut d, &id, None);
    heard(
        &mut d,
        &id,
        final_of(Source::Mic, (60_000, 62_000), "More private."),
    );
    heard(
        &mut d,
        &id,
        final_of(Source::Mic, (91_000, 93_000), "After it."),
    );
    stop(&mut d, &id, false);
    ended(&mut d, &id, EndReason::Stopped);
    let lines = lines(d.s.events());
    assert_eq!(lines, ["Before the pause.", "Just before.", "After it."]);
    let request = requested(&d);
    assert!(request.contains("After it."), "{request}");
    assert!(!request.contains("Private words") && !request.contains("More private"));
}

#[test]
fn speech_after_the_stop_is_never_written() {
    let mut d = Driver::new(Vec::new());
    let (id, started) = meeting(&mut d, vec![CaptureSource::Mic], Opened::default());
    heard(
        &mut d,
        &id,
        final_of(Source::Mic, (0, 2_000), "Shall we start?"),
    );
    at(&mut d, started + 10_000);
    stop(&mut d, &id, false);
    // The drain: what began before the stop is written, what began after
    // it is not, however long the drain runs.
    d.now = started + 300_000;
    heard(
        &mut d,
        &id,
        final_of(Source::Mic, (8_000, 11_000), "Last words."),
    );
    heard(
        &mut d,
        &id,
        final_of(Source::Mic, (12_000, 14_000), "Not for you."),
    );
    ended(&mut d, &id, EndReason::Stopped);
    assert_eq!(lines(d.s.events()), ["Shall we start?", "Last words."]);
    assert!(!requested(&d).contains("Not for you"));
}

#[test]
fn a_dictation_keeps_its_tail_and_nothing_after() {
    let mut d = Driver::new(Vec::new());
    let id = start(&mut d, CaptureKind::Dictation);
    let started = d.now;
    said(&mut d, &id, (0, 1_000), "Hello");
    at(&mut d, started + 2_000);
    stop(&mut d, &id, false);
    said(&mut d, &id, (2_300, 2_500), "there");
    said(&mut d, &id, (2_700, 3_000), "spy");
    ended(&mut d, &id, EndReason::Stopped);
    assert_eq!(lines(d.s.events()), ["Hello", "there"]);
}
