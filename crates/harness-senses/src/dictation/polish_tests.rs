// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::dictation::tests::rules;
use harness_core::capture::Evidence;

fn run(text: &str, style: Style, language: Option<&str>) -> String {
    polish(text, &rules(style, language))
}

// T-DIC-20-1
#[test]
fn fillers_removed_by_tier_and_language() {
    let s = Style::Sentences;
    let en = run("Um, so I think uh we should go", s.clone(), Some("en"));
    assert_eq!(en, "So I think we should go.");
    assert_eq!(
        run("Um die Ecke gehen", s.clone(), Some("de")),
        "Um die Ecke gehen."
    );
    assert_eq!(run("um yes", s.clone(), None), "Um yes.");
    // Not a filler: part of a word, a hyphenated word, two capitals.
    assert_eq!(
        run("go to the ER, uh-huh", s.clone(), Some("en")),
        "Go to the ER, uh-huh."
    );
    assert_eq!(
        run("the umbrella hmm.", s.clone(), Some("en")),
        "The umbrella."
    );
    assert_eq!(run("is it done um?", s.clone(), Some("en")), "Is it done?");
    // The person's own list replaces every tier; an empty one removes nothing.
    let own = ["like".to_owned()];
    let mut r = rules(s.clone(), Some("en"));
    r.fillers = Some(&own);
    assert_eq!(polish("um it is like done", &r), "Um it is done.");
    r.fillers = Some(&[]);
    assert_eq!(polish("uh it is done", &r), "Uh it is done.");
}

// T-DIC-20-2
#[test]
fn stutter_needs_three_repeats() {
    let s = Style::Sentences;
    assert_eq!(
        run("I I I think that that works", s.clone(), Some("en")),
        "I think that that works."
    );
    assert_eq!(run("go go Go, now", s.clone(), Some("en")), "Go, now.");
    assert_eq!(run("5 5 5 left", s, Some("en")), "5 5 5 left.");
}

// T-DIC-20-3
#[test]
fn literal_style_only_trims_and_removes_fillers() {
    assert_eq!(
        run("  uh git   status ", Style::Literal, Some("en")),
        "git status"
    );
    assert_eq!(run("um ls", Style::Literal, Some("en")), "um ls");
}

// T-DIC-24-3
#[test]
fn casual_tone_drops_final_full_stop() {
    let mut r = rules(Style::Chat, Some("en"));
    r.tone = Some(Tone::Casual);
    assert_eq!(polish("Sounds good.", &r), "Sounds good");
    r.tone = Some(Tone::VeryCasual);
    assert_eq!(polish("Sounds good.", &r), "sounds good");
    assert_eq!(polish("i think so. See you.", &r), "I think so. see you");
    r.tone = None;
    assert_eq!(polish("Sounds good.", &r), "Sounds good.");
    assert_eq!(polish("sounds good", &r), "Sounds good");
    // Mail: a line after the greeting.
    let mail = rules(Style::Mail, Some("en"));
    assert_eq!(
        polish("hi Ana, the report is done", &mail),
        "Hi Ana,\nThe report is done."
    );
}

// T-DIC-28-2
#[test]
fn gated_rules_need_evidence() {
    let s = Style::Sentences;
    assert_eq!(run("um ja das geht", s.clone(), None), "Um ja das geht.");
    assert_eq!(
        run("um ja das geht", s.clone(), Some("de")),
        "Um ja das geht."
    );
    assert_eq!(run("um ja das geht", s.clone(), Some("en")), "Ja das geht.");
    // Without evidence "i" stays as it is: only English writes it "I".
    assert_eq!(run("so i went", s, None), "So i went.");
    let mut unknown = rules(Style::Sentences, Some("en"));
    unknown.evidence = Evidence::unknown();
    assert_eq!(polish("er yes", &unknown), "Er yes.");
}
