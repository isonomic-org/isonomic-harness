// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The text of `senses-dictation`, rebuilt from its log by the rules.

use harness_core::capture::*;
use harness_core::*;
use harness_senses::dictation::*;
use harness_testkit::fixtures;

/// T-DIC-11-3
#[test]
fn dictation_text_rebuilt_from_transcript_events() {
    let events = fixtures::by_name("senses-dictation")
        .expect("the fixture")
        .events;
    let id = CaptureId::from("cap_0001");
    let heard: Vec<&Transcript> = events
        .iter()
        .filter_map(|e| match &e.event {
            Event::Transcript(t) if t.capture == id => Some(t),
            _ => None,
        })
        .collect();
    let texts: Vec<&str> = heard.iter().map(|t| t.text.as_str()).collect();
    assert_eq!(texts, ["We ship", "on Friday.", "Tell Ana."]);
    let evidence = events.iter().find_map(|e| match &e.event {
        Event::CaptureEnd(end) if end.capture == id => end.evidence.clone(),
        _ => None,
    });
    let delivered = events.iter().find_map(|e| match &e.event {
        Event::CaptureDelivered(d) if d.capture == id => Some(d.clone()),
        _ => None,
    });
    let delivered = delivered.expect("delivered");
    let rules = || Rules {
        style: delivered.style.clone().expect("a style"),
        tone: delivered.tone.clone(),
        evidence: evidence.clone().expect("evidence"),
        spoken: SpokenLevel::Layout,
        vocabulary: &[],
        fillers: None,
        replacements: &[],
    };
    let shaped = shape(&ShapeInput {
        segments: &texts,
        rules: rules(),
    });
    // The cursor could not be read: the fit adds one trailing space.
    let typed = fit(&shaped.text, &FitContext::default(), &rules());
    assert_eq!(typed, fixtures::senses_dictation::TYPED);
    assert_eq!(delivered.text.as_deref(), Some(typed.as_str()));
    assert_eq!(delivered.chars, Some(29));
}
