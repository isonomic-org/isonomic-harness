// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The assembler: a table for each rule.

use harness_senses::transcript::{
    Assembler, Dropped, HeardSegment, Segment, Source, Term, COMMON, MAX_CHARS, STOCK,
};

fn heard(start_ms: u64, end_ms: u64, text: &str) -> HeardSegment {
    HeardSegment {
        source: Source::Mic,
        start_ms,
        end_ms,
        text: text.into(),
        language: Some("en".into()),
        speech_ms: 0,
        local: None,
        forced: false,
        audio_ms: 0,
        work_ms: 0,
    }
}

/// One segment of 3 s through a new assembler with these terms.
fn one(terms: &[Term], text: &str) -> Option<Segment> {
    Assembler::new(terms.to_vec()).take(heard(0, 3_000, text))
}

fn sounds(written: &str, like: &[&str]) -> Term {
    Term {
        written: written.into(),
        sounds_like: like.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn text_is_cleaned() {
    for (text, want) in [
        ("  hello   there ", "hello there"),
        ("a\tb\nc\r\nd\u{2028}e", "a b c d e"),
        ("a\u{0}b\u{1b}", "ab"),
    ] {
        assert_eq!(one(&[], text).unwrap().text, want);
    }
}

#[test]
fn long_text_is_cut_between_words() {
    let text = "1234 ".repeat(1_000);
    let kept = one(&[], &text).unwrap().text;
    assert!(kept.chars().count() <= MAX_CHARS);
    assert!(kept.split(' ').all(|w| w == "1234"));
    let mut a = Assembler::default();
    a.take(heard(0, 3_000, &text));
    assert_eq!(a.dropped().cut, 1);
    let unbroken = "é".repeat(5_000);
    assert_eq!(one(&[], &unbroken).unwrap().text.chars().count(), MAX_CHARS);
    let exact = format!("{} b", "a".repeat(MAX_CHARS));
    assert_eq!(one(&[], &exact).unwrap().text.len(), MAX_CHARS);
}

#[test]
fn nothing_said_is_dropped() {
    let mut a = Assembler::default();
    for text in ["", "  ", "...", "- -", "♪♪"] {
        assert_eq!(a.take(heard(0, 3_000, text)), None, "{text:?}");
    }
    assert_eq!(
        a.dropped(),
        Dropped {
            empty: 5,
            ..Dropped::default()
        }
    );
}

#[test]
fn stock_phrases_are_dropped_when_short() {
    for text in STOCK {
        let mut a = Assembler::default();
        assert_eq!(a.take(heard(0, 1_499, text)), None, "{text}");
        assert_eq!(a.dropped().stock, 1);
        assert!(a.take(heard(9_000, 10_500, text)).is_some(), "{text}: long");
    }
    let short = |text: &str| Assembler::default().take(heard(0, 900, text));
    assert!(short("thanks for watching!").is_none());
    assert!(short("(music)").is_none());
    assert!(short("Music").is_some());
    assert!(short("Thank you Maya").is_some());
}

#[test]
fn repeats_are_dropped() {
    let mut a = Assembler::default();
    assert!(a.take(heard(0, 1_000, "See the plan.")).is_some());
    assert!(a.take(heard(2_900, 4_000, "see the plan")).is_none());
    // Within 2 s of the repeat, not of the first.
    assert!(a.take(heard(5_500, 6_000, "See the plan.")).is_none());
    assert_eq!(a.dropped().repeat, 2);
    assert!(a.take(heard(8_001, 9_000, "See the plan.")).is_some());
    // The other source has its own last segment.
    let mut other = heard(9_000, 9_500, "See the plan.");
    other.source = Source::System;
    assert!(a.take(other).is_some());
    // Said twice on purpose.
    for text in ["5", "nine nine", "New line.", "Scratch that."] {
        let mut a = Assembler::default();
        assert!(a.take(heard(0, 400, text)).is_some());
        assert!(a.take(heard(500, 900, text)).is_some(), "{text}");
    }
}

#[test]
fn near_misses_of_the_persons_words() {
    let terms = [
        Term::from("Maya"),
        Term::from("Quillaborne"),
        Term::from("Priya Raman"),
        Term::from("QVX"),
        Term::from("Q++"),
        Term::from("Zeta9"),
        sounds("Fendrel", &["fen drell", "fen d l"]),
        sounds("Siobhan", &["shivon", "cloud"]),
    ];
    for (text, want) in [
        ("hi maya,", "hi Maya,"),
        ("(mayya) said", "(Maya) said"),
        ("Mayas plan is maya's", "Mayas plan is Maya's"),
        ("mayya\u{2019}s plan", "Maya's plan"),
        (
            "use quillaborna or quilaborne.",
            "use Quillaborne or Quillaborne.",
        ),
        ("prya raman called", "Priya Raman called"),
        ("priya, raman", "priya, raman"),
        ("on fen drell now", "on Fendrel now"),
        ("ask Shivon", "ask Siobhan"),
        // Everyday words stay, whatever they are close to.
        ("may I", "may I"),
        ("a cloud", "a cloud"),
        // A short term is matched exactly.
        ("qvx and qvs", "QVX and qvs"),
        // Marks are not heard.
        ("grade Q", "grade Q"),
        // Another number is another thing.
        ("zeta8 and zeta9", "zeta8 and Zeta9"),
        ("nothing here", "nothing here"),
    ] {
        let got = one(&terms, text).unwrap();
        assert_eq!(got.text, want);
        assert_eq!(got.said, text);
    }
}

#[test]
fn near_misses_in_other_languages_are_long_words_only() {
    let mut a = Assembler::new(vec![Term::from("Luis"), Term::from("Quillaborne")]);
    let mut french = heard(0, 3_000, "avec lui et luis, quillaborna");
    french.language = Some("fr-FR".into());
    assert_eq!(
        a.take(french).unwrap().text,
        "avec lui et Luis, Quillaborne"
    );
}

#[test]
fn a_term_cannot_bring_in_a_line_break() {
    let got = one(&[sounds("rm\n-rf\u{1b}", &["zorp"])], "zorp").unwrap();
    assert_eq!(got.text, "rm -rf");
}

#[test]
fn common_words_are_never_replaced() {
    let words: Vec<&str> = COMMON.iter().flat_map(|p| p.split_whitespace()).collect();
    assert!(words.len() >= 2_000, "{}", words.len());
    assert!(
        words.windows(2).all(|w| w[0] < w[1]),
        "sorted, no word twice"
    );
    // A term one letter from each everyday word, and the word itself.
    for word in words {
        for term in [format!("{word}q"), word.to_uppercase()] {
            assert_eq!(one(&[Term::from(term)], word).unwrap().text, word);
        }
    }
}

#[test]
fn numbers_and_times() {
    let mut a = Assembler::default();
    let first = a.take(heard(100, 2_000, "one thing")).unwrap();
    assert!(a.take(heard(2_000, 2_100, "...")).is_none());
    let second = a.take(heard(1_500, 1_800, "another")).unwrap();
    assert_eq!((first.n, first.start_ms, first.end_ms), (1, 100, 2_000));
    assert_eq!(
        (second.n, second.start_ms, second.end_ms),
        (2, 2_000, 2_000)
    );
    let mut other = heard(500, 900, "elsewhere");
    other.source = Source::System;
    let third = a.take(other).unwrap();
    assert_eq!((third.n, third.start_ms), (3, 500));
}
