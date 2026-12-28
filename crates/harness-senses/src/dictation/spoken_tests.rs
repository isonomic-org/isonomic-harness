// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::dictation::polish;
use crate::dictation::tests::rules;

fn all(language: Option<&str>) -> Rules<'static> {
    Rules {
        spoken: SpokenLevel::All,
        ..rules(Style::Sentences, language)
    }
}

// T-DIC-21-1
#[test]
fn spoken_layout_and_punctuation() {
    let r = all(Some("en"));
    let said = "Dear Ana comma new line thanks for the report period";
    assert_eq!(
        polish(&spoken(said, &r), &r),
        "Dear Ana,\nThanks for the report."
    );
    let symbols = "send it to ana at sign example period com hashtag launch";
    assert_eq!(spoken(symbols, &r), "send it to ana @example. com #launch");
    assert_eq!(spoken("the a slash b test", &r), "the a/b test");
    assert_eq!(
        spoken("she said open quote yes close quote", &r),
        "she said \"yes\""
    );
    assert_eq!(spoken("one new paragraph two", &r), "one\n\nTwo");
    // Layout only: punctuation words stay.
    let layout = rules(Style::Sentences, Some("en"));
    assert_eq!(spoken("hi comma next line yes", &layout), "hi comma\nYes");
    // Off, and literal: nothing.
    let off = Rules {
        spoken: SpokenLevel::Off,
        ..all(Some("en"))
    };
    assert_eq!(spoken("a new line b", &off), "a new line b");
    let literal = Rules {
        style: Style::Literal,
        ..all(Some("en"))
    };
    assert_eq!(spoken("a new line b", &literal), "a new line b");
}

// T-DIC-21-2
#[test]
fn command_words_in_ordinary_speech_stay() {
    let r = all(Some("en"));
    for text in [
        "I read the newline docs",
        "a long period of rain",
        "comma separated values",
    ] {
        assert_eq!(spoken(text, &r), text);
    }
    // Punctuation words are English only.
    assert_eq!(spoken("un punto comma", &all(Some("it"))), "un punto comma");
}

// T-DIC-21-3
#[test]
fn spanish_layout_phrases() {
    let r = rules(Style::Sentences, Some("es"));
    assert_eq!(spoken("hola, nueva línea, adiós", &r), "hola\nAdiós");
    assert_eq!(spoken("uno NUEVO PÁRRAFO dos", &r), "uno\n\nDos");
    // Only with Spanish evidence.
    let en = rules(Style::Sentences, Some("en"));
    assert_eq!(
        spoken("hola nueva línea adiós", &en),
        "hola nueva línea adiós"
    );
}
