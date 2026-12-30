// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person's terms put back where the recogniser came close (rule
//! 7.26): candidates of one to three words are compared with each term by
//! a key of their letters and digits.

mod sound;

use crate::transcript::{distance, is_common};
use crate::words::{fold, parts};

/// Keys longer than this are skipped.
const KEY_MAX: usize = 50;
/// The best score must be under this.
const THRESHOLD: f32 = 0.18;
/// The most words in a candidate.
const WORDS: usize = 3;

/// The matcher's key of a word or term: letters and digits, lowercased.
pub fn key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The matcher's score of two keys; lower is closer. Keys whose lengths
/// differ by more than a quarter of the longer (at least 2) are never
/// close: the score is infinite.
pub fn score(a: &str, b: &str) -> f32 {
    let (x, y): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let longer = x.len().max(y.len());
    if longer == 0 || x.len().abs_diff(y.len()) > (longer / 4).max(2) {
        return f32::INFINITY;
    }
    let mut s = distance(&x, &y) as f32 / longer as f32;
    let alphabetic = |k: &str| k.chars().all(|c| c.is_ascii_alphabetic());
    if alphabetic(a) && alphabetic(b) && sound::code(a) == sound::code(b) {
        s *= 0.3;
    }
    s
}

/// A usable key: not empty, at most 50 characters, basic Latin only.
fn usable(k: &str) -> bool {
    !k.is_empty() && k.len() <= KEY_MAX && k.is_ascii()
}

/// Near-miss words become the person's terms (rule 7.26).
pub fn apply_terms(text: &str, terms: &[String]) -> String {
    let mut keyed: Vec<(String, &str)> = Vec::new();
    for t in terms {
        for k in [key(t), key(&t.replace('&', " and "))] {
            if usable(&k) && !keyed.iter().any(|(have, term)| *have == k && *term == t) {
                keyed.push((k, t));
            }
        }
    }
    if keyed.is_empty() {
        return text.to_owned();
    }
    let mut out = String::new();
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        out.push_str(&line_terms(line, &keyed));
    }
    out
}

fn line_terms(line: &str, keyed: &[(String, &str)]) -> String {
    let words: Vec<&str> = line.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        match best(&words[i..], keyed) {
            Some((n, written)) => {
                out.push(written);
                i += n;
            }
            None => {
                out.push(words[i].to_owned());
                i += 1;
            }
        }
    }
    out.join(" ")
}

/// The best replacement of a candidate starting at `words[0]`: how many
/// words it takes, and the term as written there.
fn best(words: &[&str], keyed: &[(String, &str)]) -> Option<(usize, String)> {
    let mut found: Option<(f32, usize, &str)> = None;
    for n in 1..=WORDS.min(words.len()) {
        // A candidate does not go on past a word that ends in a mark.
        if words[..n - 1].iter().any(|w| !parts(w).trail.is_empty()) {
            break;
        }
        if words[1..n].iter().any(|w| !parts(w).lead.is_empty()) {
            break;
        }
        let k = key(&words[..n].concat());
        if !usable(&k) {
            continue;
        }
        let common = n == 1 && is_common(&fold(parts(words[0]).core));
        for (term_key, term) in keyed {
            if common && *term_key != k {
                continue;
            }
            let s = score(&k, term_key);
            let better = match found {
                None => true,
                Some((b, m, _)) => s < b || (s == b && n > m),
            };
            if s < THRESHOLD && better {
                found = Some((s, n, term));
            }
        }
    }
    let (_, n, term) = found?;
    let (first, last) = (parts(words[0]), parts(words[n - 1]));
    let core: String = words[..n].join(" ");
    let letters: Vec<char> = core.chars().filter(|c| c.is_alphabetic()).collect();
    let shouted = letters.len() > 1 && letters.iter().all(|c| c.is_uppercase());
    let term = match shouted {
        true => term.to_uppercase(),
        false => term.to_owned(),
    };
    Some((n, format!("{}{term}{}", first.lead, last.trail)))
}

#[cfg(test)]
#[path = "terms_tests.rs"]
mod tests;
