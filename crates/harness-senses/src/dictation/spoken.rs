// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Spoken layout, punctuation and symbols become marks (rule 7.21).

mod tables;

use super::tokens::{capitalise, render, split, Tok};
use super::Rules;
use crate::words::{fold, parts};
use harness_core::capture::{SpokenLevel, Style};
use tables::{Attach, LAYOUT, MARKS, STOPS};

/// Spoken layout, punctuation and symbols become marks (rule 7.21), at
/// the rules' level; never in `literal`. Layout runs first: the marks
/// around a break go with it and the next word gets a capital.
pub fn spoken(text: &str, rules: &Rules<'_>) -> String {
    if rules.style == Style::Literal || rules.spoken == SpokenLevel::Off {
        return text.to_owned();
    }
    let language = rules.language();
    let layout: Vec<(&str, usize)> = LAYOUT
        .iter()
        .filter(|(l, _, _)| *l == "*" || language.as_deref() == Some(*l))
        .map(|(_, p, n)| (*p, *n))
        .collect();
    let mut toks = breaks(split(text), &layout);
    if rules.spoken == SpokenLevel::All && rules.is("en") {
        toks = marks(toks);
    }
    render(&toks)
}

/// Whether a whole segment (folded words, one space apart) is a spoken
/// command: such a segment may be said twice on purpose.
pub(crate) fn is_command(words: &str) -> bool {
    words == "scratch that" || LAYOUT.iter().any(|(_, p, _)| *p == words)
}

/// A word without accents, in lower case, with its marks around.
fn plain(word: &str) -> String {
    fold(word)
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// The length of the phrase that starts at `i`: whole words, any case,
/// accents ignored; marks only after its last word, and only those `last`
/// allows.
fn at(toks: &[Tok], i: usize, phrase: &str, last: fn(&str) -> bool) -> bool {
    let n = phrase.split(' ').count();
    phrase.split(' ').enumerate().all(|(k, want)| {
        let Some(w) = toks.get(i + k).and_then(Tok::word) else {
            return false;
        };
        let p = parts(w);
        let end = k + 1 == n;
        p.lead.is_empty() && plain(p.core) == want && (p.trail.is_empty() || (end && last(p.trail)))
    })
}

fn breaks(toks: Vec<Tok>, layout: &[(&str, usize)]) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::new();
    let mut capital = false;
    let mut i = 0;
    while i < toks.len() {
        let around = |t: &str| t.chars().all(|c| matches!(c, ',' | '.'));
        let found = layout.iter().find(|(p, _)| at(&toks, i, p, around));
        if let Some((phrase, feeds)) = found {
            if let Some(Tok::Word(before)) = out.last_mut() {
                let kept = before.trim_end_matches([',', '.']).len();
                before.truncate(kept);
            }
            out.extend(std::iter::repeat_n(Tok::Feed, *feeds));
            i += phrase.split(' ').count();
            capital = true;
            continue;
        }
        match &toks[i] {
            Tok::Word(w) if capital => out.push(Tok::Word(capitalise(w))),
            t => out.push(t.clone()),
        }
        capital &= toks[i] == Tok::Feed;
        i += 1;
    }
    out
}

fn marks(toks: Vec<Tok>) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::new();
    let mut i = 0;
    // A mark that waits for the next word.
    let mut glue: Option<(&str, Attach)> = None;
    while i < toks.len() {
        let found = MARKS.iter().find(|(phrase, _, _)| {
            let next = toks.get(i + phrase.split(' ').count()).and_then(Tok::word);
            let next = next.map(|w| fold(parts(w).core));
            let last = phrase.rsplit(' ').next().unwrap_or_default();
            let stopped = STOPS
                .iter()
                .any(|(c, s)| *c == last && next.as_deref() == Some(*s));
            !stopped && at(&toks, i, phrase, |_| false)
        });
        let Some((phrase, mark, attach)) = found else {
            match (glue.take(), &toks[i], out.last_mut()) {
                (Some((m, Attach::Join)), Tok::Word(w), Some(Tok::Word(before))) => {
                    before.push_str(m);
                    before.push_str(w);
                }
                (Some((m, _)), Tok::Word(w), _) => out.push(Tok::Word(format!("{m}{w}"))),
                (Some((m, _)), t, _) => {
                    out.push(Tok::Word(m.to_owned()));
                    out.push(t.clone());
                }
                (None, t, _) => out.push(t.clone()),
            }
            i += 1;
            continue;
        };
        i += phrase.split(' ').count();
        match (attach, out.last_mut()) {
            (Attach::Before, Some(Tok::Word(before))) => before.push_str(mark),
            (Attach::Before, _) => out.push(Tok::Word((*mark).to_owned())),
            _ => glue = Some((mark, *attach)),
        }
    }
    if let Some((m, _)) = glue {
        match out.last_mut() {
            Some(Tok::Word(before)) => before.push_str(m),
            _ => out.push(Tok::Word(m.to_owned())),
        }
    }
    out
}

#[cfg(test)]
#[path = "spoken_tests.rs"]
mod tests;
