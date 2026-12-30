// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A recogniser stuck in a loop writes the same word or phrase again and
//! again: kept once (rule AUD-17.2).

use crate::words::{fold, is_number, parts};

/// `text` (single spaces) with every run of one word 4 times or more, and
/// of one phrase of 2 to 5 words 3 times or more, kept once, until nothing
/// changes; and how many words were taken out.
pub fn collapse(text: &str) -> (String, usize) {
    let mut words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    let before = words.len();
    loop {
        let keys: Vec<String> = words.iter().map(|w| fold(parts(w).core)).collect();
        match find_run(&keys) {
            Some((at, len, times)) => {
                words.drain(at + len..at + len * times);
            }
            None => break,
        }
    }
    let removed = before - words.len();
    (words.join(" "), removed)
}

/// The first run: where it starts, the phrase's length, how many times.
fn find_run(keys: &[String]) -> Option<(usize, usize, usize)> {
    for at in 0..keys.len() {
        for len in 1..=5 {
            let need = if len == 1 { 4 } else { 3 };
            let phrase = keys.get(at..at + len)?;
            // Digits read out one at a time are said again on purpose.
            if phrase.iter().any(|w| w.is_empty() || is_number(w)) {
                continue;
            }
            let mut times = 1;
            while keys.get(at + len * times..at + len * (times + 1)) == Some(phrase) {
                times += 1;
            }
            if times >= need {
                return Some((at, len, times));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::collapse;

    #[test]
    fn runs_are_kept_once() {
        assert_eq!(collapse("no no no no way"), ("no way".into(), 3));
        assert_eq!(collapse("no no no way").0, "no no no way");
        assert_eq!(
            collapse("go on then go on then go on then ok").0,
            "go on then ok"
        );
        assert_eq!(collapse("a b a b").0, "a b a b");
    }
}
