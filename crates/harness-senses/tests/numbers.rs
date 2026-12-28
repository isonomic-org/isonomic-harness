// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Over random speech: no number is ever lost, changed or moved, and the
//! literal style is always one line.

use harness_senses::dictate::{join, polish, Style};
use harness_senses::transcript::{Assembler, HeardSegment, Source, Term};
use harness_testkit::gen::Lcg;

const WORDS: &[&str] = &[
    "the",
    "the",
    "um",
    "uh",
    "er",
    "i",
    "had",
    "had",
    "euh",
    "ähm",
    "eh",
    "plan",
    "maya",
    "mayya",
    "send",
    "very",
    "new",
    "line",
    "paragraph",
    "\"um\"",
    "dr",
    "no",
    "yes",
    "go",
    "go",
    "(so)",
    "quillaborna",
    "that",
    "nous",
    "example.com",
    "—",
    "🎉",
];
const NUMBERS: &[&str] = &[
    "1",
    "5",
    "5",
    "12",
    "12",
    "1,000",
    "3.5",
    "10%",
    "$20",
    "5:30",
    "2026-12-23",
    "v2",
    "x86",
    "one",
    "one",
    "two",
    "twenty-one",
    "nine",
    "hundred",
    "oh",
    "deux",
    "drei",
    "(7)",
    "#8",
    "½",
    "twelfth",
    "twentieth",
    "veintiuno",
    "doscientos",
    "einundzwanzig",
    "dreihundert",
    "vingt-et-un",
];
const MARKS: &[&str] = &["", "", "", "", "", ",", ".", "?", "!", "...", ":"];

fn pick<'a>(rng: &mut Lcg, from: &[&'a str]) -> &'a str {
    from[rng.below(from.len() as u32) as usize]
}

/// The numbers of a text in order, with their signs, without the marks of
/// the sentence or case.
fn numbers(text: &str) -> Vec<String> {
    let known: Vec<String> = NUMBERS.iter().map(|n| bare(n)).collect();
    text.split_whitespace()
        .map(bare)
        .filter(|w| known.contains(w))
        .collect()
}

fn bare(word: &str) -> String {
    word.trim_end_matches([',', '.', '?', '!', ':'])
        .to_lowercase()
}

#[test]
fn no_number_is_lost() {
    let mut rng = Lcg(7);
    for round in 0..6_000 {
        let terms = ["Maya", "Quillaborne", "Fivem", "Ninex", "x87", "Wine"];
        let mut assembler = Assembler::new(terms.map(Term::from).to_vec());
        let language = pick(&mut rng, &["en", "es", "fr", "de", "ar", ""]);
        let mut segments = Vec::new();
        let mut said = String::new();
        for at in 0..=u64::from(rng.below(4)) {
            let mut text = String::new();
            for _ in 0..rng.below(12) {
                let from = if rng.chance(35) { NUMBERS } else { WORDS };
                text.push_str(pick(&mut rng, from));
                text.push_str(pick(&mut rng, MARKS));
                text.push(' ');
            }
            let kept = assembler.take(HeardSegment {
                source: Source::Mic,
                start_ms: at * 5_000,
                end_ms: at * 5_000 + 2_000,
                text: text.clone(),
                language: Some(language.into()),
                speech_ms: 0,
                local: None,
                forced: false,
                audio_ms: 0,
                work_ms: 0,
            });
            if let Some(segment) = kept {
                said.push_str(&text);
                segments.push(segment);
            }
        }
        for style in [Style::Sentences, Style::Chat, Style::Literal] {
            let typed = polish(&join(&segments), style, language);
            assert_eq!(
                numbers(&typed),
                numbers(&said),
                "round {round}, {language}: {said:?}"
            );
            assert!(style != Style::Literal || !typed.contains('\n'));
            assert!(!typed.contains("  "), "{typed:?}");
        }
    }
}
