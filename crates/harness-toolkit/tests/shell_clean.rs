// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The output cleaner over random text split anywhere, and over a
//! sequence that never ends.

mod shell_common;

use harness_toolkit::shell::clean::{clean, Cleaner, CARRY_MAX};
use shell_common::Rng;

const PIECES: &[&str] = &[
    "plain ",
    "é",
    "\t",
    "\n",
    "\u{1b}[31m",
    "\u{1b}[0m",
    "\u{1b}]0;title\u{7}",
    "\u{1b}]8;;x\u{1b}\\",
    "\u{1b}7",
    "\u{1b}",
    "[",
    "\u{7}",
    "\u{7f}",
    "\r",
    "\r\n",
    "\u{8}",
];

/// One random text of up to 4 KiB.
fn random_text(rng: &mut Rng, with_rewrites: bool) -> String {
    let mut s = String::new();
    let most = rng.next(4_097) as usize;
    while s.len() < most {
        let p = PIECES[rng.next(PIECES.len() as u64) as usize];
        if !with_rewrites && (p.contains('\r') || p.contains('\u{8}')) {
            continue;
        }
        s.push_str(p);
    }
    s
}

/// `text` cut at three random character boundaries, cleaned in order
/// with one cleaner, and joined.
fn chunked(rng: &mut Rng, text: &str) -> String {
    let mut cuts: Vec<usize> = (0..3)
        .map(|_| {
            let mut at = rng.next(text.len() as u64 + 1) as usize;
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            at
        })
        .collect();
    cuts.sort_unstable();
    let mut c = Cleaner::new();
    let mut out = String::new();
    let mut from = 0;
    for at in cuts.into_iter().chain([text.len()]) {
        out.push_str(&c.push(&text[from..at]));
        from = at;
    }
    out.push_str(&c.finish());
    out
}

// T-SHL-04-2
#[test]
fn cleaning_is_the_same_for_any_chunking() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for case in 0..500 {
        // A carriage return or a backspace after a split can only take
        // back what was not handed back yet (the prompt is shown at
        // once), so the equality is over text without them; every text
        // is checked for what is left in it.
        let rewrites = case % 2 == 1;
        let text = random_text(&mut rng, rewrites);
        let got = chunked(&mut rng, &text);
        if !rewrites {
            assert_eq!(got, clean(&text), "case {case}: {text:?}");
        }
        assert!(got.chars().count() <= text.chars().count(), "case {case}");
        let control = got
            .chars()
            .find(|c| (*c < ' ' && !matches!(c, '\n' | '\t')) || *c == '\u{7f}');
        assert_eq!(control, None, "case {case}: {got:?}");
    }
}

// T-SHL-04-3
#[test]
fn an_unterminated_sequence_never_holds_more_than_256_bytes() {
    let text = format!("\u{1b}]{}\nok\n", "a".repeat(10_000));
    let mut c = Cleaner::new();
    let mut out = String::new();
    for chunk in text.as_bytes().chunks(100) {
        out.push_str(&c.push(std::str::from_utf8(chunk).unwrap()));
        assert!(c.held() <= CARRY_MAX, "{}", c.held());
    }
    out.push_str(&c.finish());
    assert!(out.ends_with("ok\n"), "{out:?}");
}
