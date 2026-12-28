// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn terms(list: &[&str]) -> Vec<String> {
    list.iter().map(|t| (*t).to_owned()).collect()
}

// T-DIC-26-1
#[test]
fn ngram_term_match_joins_words() {
    let t = terms(&["ChargeBee"]);
    assert_eq!(
        apply_terms("we use Charge B for billing", &t),
        "we use ChargeBee for billing"
    );
    assert_eq!(apply_terms("CHARGE BEE!", &t), "CHARGEBEE!");
    let t = terms(&["Q2", "R&D"]);
    assert_eq!(
        apply_terms("plans for q2 from r and d", &t),
        "plans for Q2 from R&D"
    );
    assert_eq!(key("Charge-Bee 2"), "chargebee2");
    assert!(score("chargeb", "chargebee") < 0.18);
    assert!(score("a", "abcdefgh").is_infinite());
}

// T-DIC-26-2
#[test]
fn common_words_and_punctuation_boundaries() {
    let t = terms(&["Ana", "ChargeBee"]);
    assert_eq!(apply_terms("and then", &t), "and then");
    assert_eq!(apply_terms("Charge B, che", &t), "ChargeBee, che");
    assert_eq!(apply_terms("ask anna.", &t), "ask Ana.");
}

// T-DIC-26-3
#[test]
fn long_and_other_script_terms_are_hints_only() {
    let t = terms(&[
        "Internationalisierungsbeauftragtenversammlungsprotokoll",
        "東京",
    ]);
    for text in [
        "the Internationalisierungsbeauftragtenversammlungsprotokol is ready",
        "meet in 東亰",
    ] {
        assert_eq!(apply_terms(text, &t), text);
    }
}
