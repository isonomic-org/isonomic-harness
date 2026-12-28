// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The assembler's rules for a meeting: cleaning, echo, the person's words
//! and the language.

use harness_core::capture::{CaptureKind, CaptureSource};
use harness_senses::transcript::*;

fn heard(source: Source, start_ms: u64, end_ms: u64, text: &str) -> HeardSegment {
    HeardSegment {
        source,
        start_ms,
        end_ms,
        text: text.into(),
        language: Some("en".into()),
        speech_ms: (end_ms - start_ms) as u32,
        audio_ms: (end_ms - start_ms) as u32,
        ..HeardSegment::default()
    }
}

fn meeting(terms: &[&str]) -> Assembler {
    let both = [CaptureSource::Mic, CaptureSource::System];
    Assembler::for_kind(
        &CaptureKind::Meeting,
        &both,
        terms.iter().map(|t| Term::from(*t)).collect(),
    )
}

// T-AUD-17-1
#[test]
fn short_stock_phrase_needs_low_speech_evidence() {
    let mut a = meeting(&[]);
    let said = |speech_ms| HeardSegment {
        speech_ms,
        ..heard(Source::System, 0, 4_000, "Thank you.")
    };
    assert!(a.take(said(250)).is_none());
    assert_eq!(a.dropped().stock, 1);
    assert!(a.take(said(900)).is_some());
}

// T-AUD-17-2
#[test]
fn caption_artefact_is_always_dropped() {
    let mut a = meeting(&[]);
    for text in [
        "Thanks for watching!",
        "[BLANK_AUDIO]",
        "Subtitles by the community",
        "(music)",
    ] {
        assert!(
            a.take(heard(Source::System, 0, 9_000, text)).is_none(),
            "{text}"
        );
    }
    assert_eq!(a.dropped().stock, 4);
    assert_eq!(STOCK_ALWAYS.len(), 24);
    assert_eq!(STOCK_SHORT.len(), 12);
}

// T-AUD-17-3
#[test]
fn loops_are_collapsed_or_dropped() {
    let mut a = meeting(&[]);
    let kept = a
        .take(heard(
            Source::System,
            0,
            5_000,
            "we need we need we need the budget",
        ))
        .unwrap();
    assert_eq!(kept.text, "we need the budget");
    let looped = "the the the the the the the the the the the the done";
    assert!(a
        .take(heard(Source::System, 6_000, 9_000, looped))
        .is_none());
    assert_eq!(a.dropped().looped, 1);
    // Digits read out one at a time are kept.
    let digits = a
        .take(heard(Source::System, 10_000, 12_000, "4 4 4 4 2"))
        .unwrap();
    assert_eq!(digits.text, "4 4 4 4 2");
}

// T-AUD-17-4
#[test]
fn cleaning_is_idempotent_and_never_empty() {
    for text in [
        "  hi\tthere\u{7}  ",
        "go go go go now now now now",
        "ok then ok then ok then",
        "a",
    ] {
        let once = collapse(
            text.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .as_str(),
        )
        .0;
        assert_eq!(collapse(&once).0, once, "{text}");
        let mut a = meeting(&[]);
        if let Some(s) = a.take(heard(Source::System, 0, 3_000, text)) {
            assert!(!s.text.is_empty() && s.text.chars().any(char::is_alphanumeric));
        }
    }
}

// T-AUD-18-1
#[test]
fn echo_dropped_when_signal_says_bleed() {
    let mut a = meeting(&[]);
    let bleed = HeardSegment {
        local: Some(12),
        ..heard(Source::Mic, 0, 3_000, "the numbers look good")
    };
    assert!(a.take(bleed).is_none());
    assert_eq!(a.dropped().echo, 1);
    let own = HeardSegment {
        local: Some(80),
        ..heard(Source::Mic, 4_000, 6_000, "the numbers look good")
    };
    assert!(a.take(own).is_some());
    // A system segment is never dropped as echo.
    let sys = HeardSegment {
        local: Some(0),
        ..heard(Source::System, 7_000, 9_000, "next slide please")
    };
    assert!(a.take(sys).is_some());
}

// T-AUD-18-2
#[test]
fn short_double_talk_is_kept() {
    let mut a = meeting(&[]);
    assert!(a
        .take(heard(Source::System, 0, 2_000, "yes I agree"))
        .is_some());
    let both = HeardSegment {
        local: Some(30),
        ..heard(Source::Mic, 500, 1_500, "I agree")
    };
    assert!(a.take(both).is_some(), "under three words is kept");
}

// T-AUD-18-3
#[test]
fn text_rule_needs_similarity_point_six_inside_window() {
    let mut a = meeting(&[]);
    assert!(a
        .take(heard(
            Source::System,
            0,
            3_000,
            "we ship the release on friday"
        ))
        .is_some());
    let echo = HeardSegment {
        local: Some(35),
        ..heard(Source::Mic, 1_000, 3_000, "we ship the release on monday")
    };
    assert!(a.take(echo).is_none(), "held");
    // The computer's sound reaches past the window: the echo is decided.
    assert!(a
        .take(heard(Source::System, 4_000, 6_000, "then the notes"))
        .is_some());
    assert!(a.release(6_000).is_empty());
    assert_eq!(a.dropped().echo, 1);
    assert!(
        similarity(
            "we ship the release on monday",
            "we ship the release on friday"
        ) >= 600
    );
    // Far outside the window the same words are the person's.
    let late = HeardSegment {
        local: Some(35),
        ..heard(Source::Mic, 20_000, 22_000, "we ship the release on friday")
    };
    assert!(a.take(late).is_none());
    assert_eq!(a.release(24_500).len(), 1);
}

// T-AUD-19-1
#[test]
fn near_miss_of_long_word_is_replaced() {
    let mut a = meeting(&["Kubernetes", "Okonkwo"]);
    let s = a
        .take(heard(
            Source::System,
            0,
            3_000,
            "ask okonkwa about kubernetis",
        ))
        .unwrap();
    assert_eq!(s.text, "ask Okonkwo about Kubernetes");
    assert_eq!(a.corrected(), 2);
}

// T-AUD-19-2
#[test]
fn short_and_common_words_are_never_replaced() {
    let mut a = meeting(&["Ada", "Hous"]);
    let s = a
        .take(heard(Source::System, 0, 3_000, "add the house to it"))
        .unwrap();
    assert_eq!(s.text, "add the house to it");
    assert_eq!(a.corrected(), 0);
}

// T-AUD-19-3
#[test]
fn vocabulary_only_segment_on_near_silence_is_dropped() {
    let mut a = meeting(&["Isonomic"]);
    let ghost = HeardSegment {
        speech_ms: 120,
        ..heard(Source::System, 0, 3_000, "Isonomic.")
    };
    assert!(a.take(ghost).is_none());
    assert_eq!(a.dropped().stock, 1);
    let said = HeardSegment {
        speech_ms: 900,
        ..heard(Source::System, 4_000, 6_000, "Isonomic.")
    };
    assert!(a.take(said).is_some());
}

// T-AUD-20-1
#[test]
fn short_segment_follows_majority_language() {
    let mut a = meeting(&[]);
    a.take(heard(Source::System, 0, 8_000, "we start with the budget"));
    let odd = HeardSegment {
        language: Some("nl".into()),
        ..heard(Source::System, 9_000, 10_500, "oké dan")
    };
    assert_eq!(a.take(odd).unwrap().language.as_deref(), Some("en"));
}

// T-AUD-20-2
#[test]
fn long_segment_keeps_its_detected_language() {
    let mut a = meeting(&[]);
    a.take(heard(Source::System, 0, 8_000, "we start with the budget"));
    let de = HeardSegment {
        language: Some("de".into()),
        ..heard(
            Source::System,
            9_000,
            13_000,
            "dann reden wir über das Budget",
        )
    };
    assert_eq!(a.take(de).unwrap().language.as_deref(), Some("de"));
    let shares = a.languages();
    assert_eq!((shares[0].language.as_str(), shares[0].percent), ("en", 67));
    assert_eq!((shares[1].language.as_str(), shares[1].percent), ("de", 33));
}
