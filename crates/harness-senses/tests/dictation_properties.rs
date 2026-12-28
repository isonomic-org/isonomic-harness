// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dictation rules over many generated inputs.

use harness_core::capture::{Evidence, EvidenceKind, SpokenLevel, Style};
use harness_senses::dictation::{deliverable, polish, Rules};

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.next(from.len() as u64) as usize]
    }
}

const WORDS: &[&str] = &[
    "um", "we", "ship", "the", "the", "the", "plan", "uh", "on", "friday", "i", "think", "so",
    "hmm", "period", "new", "line", "er", "and", "and", "and",
];

// T-DIC-20-4
#[test]
fn numbers_and_terms_survive_polish() {
    let terms: Vec<String> = ["Isonomic", "Ana", "Q2"]
        .iter()
        .map(|t| (*t).to_owned())
        .collect();
    let mut rng = Rng(2004);
    for round in 0..1_000 {
        let mut words: Vec<String> = Vec::new();
        let mut numbers = Vec::new();
        for _ in 0..(3 + rng.next(10)) {
            words.push(rng.pick(WORDS).to_owned());
        }
        for _ in 0..(1 + rng.next(3)) {
            let n = rng.next(100_000).to_string();
            let at = rng.next(words.len() as u64 + 1) as usize;
            words.insert(at, n.clone());
            numbers.push(n);
        }
        let term = terms[round % terms.len()].clone();
        let at = rng.next(words.len() as u64 + 1) as usize;
        words.insert(at, term.clone());
        let text = words.join(" ");
        for style in [Style::Sentences, Style::Chat, Style::Mail, Style::Literal] {
            let rules = Rules {
                style: style.clone(),
                tone: None,
                evidence: Evidence {
                    kind: EvidenceKind::Selected,
                    language: Some("en".into()),
                },
                spoken: SpokenLevel::All,
                vocabulary: &terms,
                fillers: None,
                replacements: &[],
            };
            let out = polish(&text, &rules);
            for n in &numbers {
                assert!(
                    out.contains(n.as_str()),
                    "{style:?}: {n} lost from {text:?}: {out:?}"
                );
            }
            assert!(
                out.contains(term.as_str()),
                "{style:?}: {term} lost from {text:?}: {out:?}"
            );
        }
    }
}

// T-DIC-24-2
#[test]
fn literal_delivery_is_one_line() {
    const PARTS: &[&str] = &[
        "a", "b c", "\n", "\r", "\r\n", "\t", "\u{1b}", "\u{7}", "\u{85}", "\u{2028}", "\u{2029}",
        "\u{7f}", "é", " ",
    ];
    let mut rng = Rng(2402);
    for _ in 0..1_000 {
        let text: String = (0..(1 + rng.next(20))).map(|_| rng.pick(PARTS)).collect();
        let one = deliverable(&text, &Style::Literal);
        let bad = |c: char| c < ' ' || matches!(c, '\u{7f}' | '\u{85}' | '\u{2028}' | '\u{2029}');
        assert!(!one.chars().any(bad), "{text:?} gave {one:?}");
        for style in [Style::Sentences, Style::Chat, Style::Mail] {
            let out = deliverable(&text, &style);
            assert!(
                !out.chars().any(|c| c != '\n' && (c.is_control() || bad(c))),
                "{style:?}: {out:?}"
            );
        }
    }
}

// T-DIC-01-4
#[test]
fn random_edges_never_double_start() {
    use harness_senses::dictation::keys::*;
    let mut rng = Rng(104);
    let modes = [Mode::Hold, Mode::Toggle, Mode::HoldOrTap];
    let bindings = [Binding::Dictate, Binding::DictatePolish];
    for round in 0..1_000 {
        let settings = KeySettings {
            mode: modes[round % 3],
            double_tap_lock: rng.next(2) == 0,
            ..KeySettings::default()
        };
        let mut m = KeyMachine::new(settings);
        let mut now = 0u64;
        let mut down = [false; 2];
        let mut open: Option<Binding> = None;
        let mut check = |effects: Vec<KeyEffect>, m: &mut KeyMachine, now: u64| {
            for e in effects {
                match e {
                    KeyEffect::Start { binding, .. } => {
                        assert_eq!(open, None, "round {round}: a second start");
                        open = Some(binding);
                    }
                    KeyEffect::Stop { binding } => {
                        assert_eq!(
                            open.take(),
                            Some(binding),
                            "round {round}: stop without start"
                        );
                        let again = m.finished(now);
                        assert!(again.len() <= 1);
                        if let Some(KeyEffect::Start { binding, .. }) = again.first() {
                            open = Some(*binding);
                        }
                    }
                    KeyEffect::Discard { binding } | KeyEffect::Cancel { binding } => {
                        assert_eq!(
                            open.take(),
                            Some(binding),
                            "round {round}: end without start"
                        );
                    }
                    _ => {}
                }
            }
        };
        for _ in 0..(1 + rng.next(40)) {
            let gap = rng.next(2_001);
            let until = now + gap;
            while now + 10 <= until {
                now += 10;
                let t = m.tick(now);
                check(t, &mut m, now);
            }
            now = until;
            let k = rng.next(2) as usize;
            down[k] = !down[k];
            let edge = KeyEdge {
                binding: bindings[k],
                down: down[k],
                at_ms: now,
                external: false,
            };
            let e = m.edge(edge);
            check(e, &mut m, now);
        }
    }
}
