// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::dictation::tests::rules;

fn at(before: Option<char>, after: Option<char>) -> FitContext {
    FitContext {
        before,
        after,
        selection: false,
    }
}

// T-DIC-23-1
#[test]
fn leading_space_from_previous_character() {
    let r = rules(Style::Sentences, Some("en"));
    let text = "How are you.";
    let want = [
        (Some('o'), " How are you."),
        (Some(' '), "How are you."),
        (Some('@'), "How are you."),
        (Some('('), "How are you."),
    ];
    for (before, fitted) in want {
        assert_eq!(fit(text, &at(before, None), &r), fitted, "{before:?}");
    }
    // A selection is replaced as it is.
    let selected = FitContext {
        selection: true,
        ..at(Some('o'), None)
    };
    assert_eq!(fit(text, &selected, &r), text);
    assert_eq!(fit("今日", &at(Some('は'), None), &r), "今日");
}

// T-DIC-23-2
#[test]
fn continuation_lowercases_first_word_but_not_terms() {
    let terms = ["Isonomic".to_owned()];
    let mut r = rules(Style::Sentences, Some("en"));
    r.vocabulary = &terms;
    assert_eq!(
        fit("We should go.", &at(Some(','), None), &r),
        " we should go."
    );
    assert_eq!(
        fit("Isonomic ships today.", &at(Some(','), None), &r),
        " Isonomic ships today."
    );
    assert_eq!(fit("I can.", &at(Some(','), None), &r), " I can.");
    assert_eq!(fit("NASA can.", &at(Some(','), None), &r), " NASA can.");
    let de = rules(Style::Sentences, Some("de"));
    assert_eq!(fit("Wir gehen.", &at(Some(','), None), &de), " Wir gehen.");
    // Before a word: no full stop, and a space.
    assert_eq!(fit("Hello.", &at(Some(' '), Some('w')), &r), "Hello ");
    assert_eq!(fit("Hello.", &at(Some(' '), Some('.')), &r), "Hello");
}

// T-DIC-23-3
#[test]
fn unknown_context_falls_back_to_trailing_space() {
    let r = rules(Style::Sentences, Some("en"));
    assert_eq!(fit("Hello.", &at(None, None), &r), "Hello. ");
    assert_eq!(fit("今日は。", &at(None, None), &r), "今日は。");
    let literal = rules(Style::Literal, Some("en"));
    assert_eq!(fit("ls -la", &at(None, None), &literal), "ls -la");
}
