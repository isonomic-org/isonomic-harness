// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::dictation::tests::rules;
use harness_core::capture::Style;

// T-DIC-22-1
#[test]
fn scratch_that_removes_previous_sentence() {
    let en = rules(Style::Sentences, Some("en"));
    let said = "Send it Monday. Scratch that. Send it Tuesday.";
    assert_eq!(retract(said, &en), "Send it Tuesday.");
    assert_eq!(
        retract("We met. Book it Friday, delete that", &en),
        "We met."
    );
    assert_eq!(retract("one\ntwo. scratch that. three", &en), "one\nthree");
    // A cue alone leaves nothing to type.
    assert_eq!(retract("scratch that", &en), "");
    let es = rules(Style::Sentences, Some("es"));
    assert_eq!(
        retract("Hola. Mañana no. Borra eso. Hoy sí.", &es),
        "Hola. Hoy sí."
    );
}

// T-DIC-22-2
#[test]
fn cue_inside_a_sentence_is_speech() {
    let en = rules(Style::Sentences, Some("en"));
    for said in [
        "We should scratch that itch",
        "I actually enjoyed the movie",
        "no wait, Friday",
    ] {
        assert_eq!(retract(said, &en), said);
    }
    // Without the language's evidence nothing is a cue.
    let unknown = rules(Style::Sentences, None);
    assert_eq!(retract("Go. Scratch that.", &unknown), "Go. Scratch that.");
}
