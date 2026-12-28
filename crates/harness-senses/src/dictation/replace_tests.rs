// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::dictation::tests::rules;
use harness_core::capture::Style;

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(t, o)| ((*t).to_owned(), (*o).to_owned()))
        .collect()
}

// T-DIC-27-1
#[test]
fn longest_trigger_wins_and_no_chain() {
    let p = pairs(&[
        ("link", "URL"),
        ("meeting link", "https://example.com/m/42"),
        ("a", "b"),
        ("b", "c"),
    ]);
    let mut r = rules(Style::Sentences, Some("en"));
    r.replacements = &p;
    assert_eq!(
        replace("send the meeting link", &r),
        "send the https://example.com/m/42"
    );
    assert_eq!(replace("a", &r), "b");
    let m = mask("a link and a b", &r);
    assert_eq!(m.text, "{{1}} {{2}} and {{3}} {{4}}");
    assert_eq!(m.outputs, ["b", "URL", "b", "c"]);
}

// T-DIC-27-2
#[test]
fn triggers_match_whole_words_only() {
    let p = pairs(&[("ask", "ASK"), ("my address", "1 Example Road")]);
    let terms = ["Taskmaster ask".to_owned()];
    let mut r = rules(Style::Sentences, Some("en"));
    r.replacements = &p;
    for (said, want) in [
        ("task list", "task list"),
        ("ask Ana", "ASK Ana"),
        ("Ask, then go", "ASK, then go"),
    ] {
        assert_eq!(replace(said, &r), want);
    }
    // The whole text, marks and case aside.
    assert_eq!(replace("My address.", &r), "1 Example Road");
    // Never inside a term.
    r.vocabulary = &terms;
    assert_eq!(
        replace("the taskmaster ask list", &r),
        "the taskmaster ask list"
    );
}

#[test]
fn unmask_needs_each_token_once() {
    let outs = ["x".to_owned(), "y".to_owned()];
    assert_eq!(
        unmask("{{2}} then {{1}}", &outs).as_deref(),
        Some("y then x")
    );
    assert_eq!(unmask("{{1}}", &outs), None);
    assert_eq!(unmask("{{1}} {{1}} {{2}}", &outs), None);
    assert_eq!(unmask("{{1}} {{2}} {{3}}", &outs), None);
    assert_eq!(
        unmask("{{ a }} {{1}}{{2}}", &outs).as_deref(),
        Some("{{ a }} xy")
    );
}
