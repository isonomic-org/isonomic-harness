// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person's own words, put back where the recogniser came close.

use super::common::is_common;
use crate::words::{fold, is_number, parts, primary};

/// One entry of the person's dictionary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Term {
    /// The word or phrase as the person writes it.
    pub written: String,
    /// What it sounds like, as a recogniser may write it. Matched exactly,
    /// ignoring case.
    pub sounds_like: Vec<String>,
}

impl From<&str> for Term {
    fn from(written: &str) -> Self {
        Term {
            written: written.to_owned(),
            sounds_like: Vec::new(),
        }
    }
}

impl From<String> for Term {
    fn from(written: String) -> Self {
        Term {
            written,
            sounds_like: Vec::new(),
        }
    }
}

/// A term under this many letters is matched exactly, never as a near
/// miss: every short word is one letter from another.
const NEAR_FROM: usize = 4;

/// Words of a term longer than this may be two letters off, not one.
const LONG_WORD: usize = 8;

/// One way a term can be heard.
#[derive(Clone, Debug)]
struct Form {
    term: usize,
    words: Vec<String>,
    /// Only an exact match counts (a "sounds like").
    exact: bool,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Vocabulary {
    written: Vec<String>,
    forms: Vec<Form>,
    longest: usize,
}

impl Vocabulary {
    pub(super) fn new(terms: Vec<Term>) -> Self {
        let mut out = Vocabulary::default();
        for term in terms {
            // One line, single spaces: a term cannot bring in a line break.
            let written = super::clean(&term.written);
            if written.is_empty() {
                continue;
            }
            let index = out.written.len();
            out.add(index, &written, false);
            for heard in &term.sounds_like {
                out.add(index, heard, true);
            }
            out.written.push(written);
        }
        out
    }

    fn add(&mut self, term: usize, text: &str, exact: bool) {
        let mut words = Vec::new();
        for token in text.split_whitespace() {
            let p = parts(token);
            // Marks are not heard, so "C++" would match every "C".
            if p.core.is_empty() || !p.lead.is_empty() || !p.trail.is_empty() {
                return;
            }
            words.push(fold(p.core));
        }
        if !words.is_empty() {
            self.longest = self.longest.max(words.len());
            self.forms.push(Form { term, words, exact });
        }
    }

    /// Whether every word of `text` is a word of some term.
    pub(super) fn covers(&self, text: &str) -> bool {
        let mut any = false;
        for token in text.split(' ') {
            let word = fold(parts(token).core);
            if word.is_empty() {
                continue;
            }
            any = true;
            let known = |w: &String| fold(w).split(' ').any(|t| fold(parts(t).core) == word);
            if !self.written.iter().any(known) {
                return false;
            }
        }
        any
    }

    /// `text` (single spaces) with every match written as the person
    /// does, and how many words were replaced (not counting a change of
    /// case alone).
    pub(super) fn apply(&self, text: &str, language: Option<&str>) -> (String, u32) {
        if self.forms.is_empty() {
            return (text.to_owned(), 0);
        }
        let mut replaced = 0;
        // The everyday words that must stay are English ones, so in any
        // other language only long words may be near misses.
        let english = language.is_none_or(|l| matches!(primary(l).as_str(), "" | "en"));
        let tokens: Vec<&str> = text.split(' ').collect();
        let heard: Vec<String> = tokens.iter().map(|t| fold(parts(t).core)).collect();
        let mut out: Vec<String> = Vec::with_capacity(tokens.len());
        let mut at = 0;
        while at < tokens.len() {
            match self.best(&tokens[at..], &heard[at..], english) {
                Some((count, term, ending)) => {
                    let said = heard[at..at + count].join(" ");
                    replaced += u32::from(said != fold(&self.written[term]));
                    let last = parts(tokens[at + count - 1]);
                    out.push(format!(
                        "{}{}{ending}{}",
                        parts(tokens[at]).lead,
                        self.written[term],
                        last.trail
                    ));
                    at += count;
                }
                None => {
                    out.push(tokens[at].to_owned());
                    at += 1;
                }
            }
        }
        (out.join(" "), replaced)
    }

    /// The best match that starts at the first token: how many tokens it
    /// takes, the term, and an ending to keep. Longer matches win, then
    /// closer ones, then the earlier term.
    fn best<'a>(
        &self,
        tokens: &[&'a str],
        heard: &'a [String],
        english: bool,
    ) -> Option<(usize, usize, &'a str)> {
        for count in (1..=self.longest.min(tokens.len())).rev() {
            if !one_phrase(&tokens[..count]) {
                continue;
            }
            let mut found: Option<(usize, usize, &'a str)> = None;
            for form in self.forms.iter().filter(|f| f.words.len() == count) {
                if let Some((off, ending)) = form.distance(&heard[..count], english) {
                    if found.is_none_or(|(best, ..)| off < best) {
                        found = Some((off, form.term, ending));
                    }
                }
            }
            if let Some((_, term, ending)) = found {
                return Some((count, term, ending));
            }
        }
        None
    }
}

/// No marks between these words: "York, New" is not one name.
fn one_phrase(tokens: &[&str]) -> bool {
    let last = tokens.len() - 1;
    tokens.iter().enumerate().all(|(i, t)| {
        let p = parts(t);
        !p.core.is_empty() && (i == 0 || p.lead.is_empty()) && (i == last || p.trail.is_empty())
    })
}

impl Form {
    /// How many letters off `heard` is, and the ending ("'s", "s") it has
    /// beyond the term; `None` when it is not this term.
    fn distance<'a>(&self, heard: &'a [String], english: bool) -> Option<(usize, &'a str)> {
        let last = heard.len() - 1;
        let mut total = 0;
        let mut ending = "";
        for (i, (word, want)) in heard.iter().zip(&self.words).enumerate() {
            if word == want {
                // An everyday word alone stays as it is; inside a phrase
                // the rest of the phrase says what is meant.
                if last == 0 && is_common(word) {
                    return None;
                }
                continue;
            }
            // Only the last word can carry an ending.
            let stem = |suffix: &str| i == last && word.strip_suffix(suffix) == Some(want);
            if !is_common(word) && (stem("'s") || stem("s")) {
                ending = &word[want.len()..];
                continue;
            }
            if self.exact {
                return None;
            }
            let (base, own) = match word.strip_suffix("'s") {
                Some(base) if i == last && !want.ends_with("'s") => (base, "'s"),
                _ => (word.as_str(), ""),
            };
            total += near(base, want, english)?;
            ending = own;
        }
        Some((total, ending))
    }
}

/// The edit distance from `heard` to `want` when it is small enough for a
/// near miss.
fn near(heard: &str, want: &str, english: bool) -> Option<usize> {
    let (a, b): (Vec<char>, Vec<char>) = (heard.chars().collect(), want.chars().collect());
    let long = a.len() > LONG_WORD;
    let limit = if long { 2 } else { 1 };
    if b.len() < NEAR_FROM || a.len().abs_diff(b.len()) > limit || !(english || long) {
        return None;
    }
    // A different number is a different thing, never a near miss.
    if is_common(heard) || is_number(heard) || is_number(want) {
        return None;
    }
    let off = distance(&a, &b);
    (off <= limit).then_some(off)
}

/// Letters to add, drop or change to turn `a` into `b`.
pub(crate) fn distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let change = diagonal + usize::from(x != y);
            diagonal = row[j + 1];
            row[j + 1] = change.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}
