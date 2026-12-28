// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The rules' clean-up (rules 7.20 and 7.24.2 to 7.24.4): fillers,
//! stutters, capitals, the ending, a mail greeting and the tone. No step
//! changes a digit run, a vocabulary term or a mask token.

mod fillers;

use super::tokens::{capitalise, ends_sentence, is_token, lower_first, render, split, Tok};
use super::Rules;
use crate::words::{fold, parts};
use harness_core::capture::{Style, Tone};

/// Fillers, stutters, capitals, ending, tone (rules 7.20, 7.24.4). In the
/// style `literal` only the trim and the universal fillers run.
pub fn polish(text: &str, rules: &Rules<'_>) -> String {
    let literal = rules.style == Style::Literal;
    let mut toks = split(text);
    trim_feeds(&mut toks);
    let fillers = fillers::active(rules, !literal);
    let mut toks = without_fillers(toks, &fillers);
    if literal {
        return render(&toks);
    }
    toks = without_stutters(toks);
    if rules.style == Style::Mail {
        greeting(&mut toks);
    }
    capitals(&mut toks, rules);
    ending(&mut toks, &rules.style);
    if matches!(rules.style, Style::Chat | Style::Mail) {
        tone(&mut toks, rules);
    }
    trim_feeds(&mut toks);
    render(&toks)
}

fn trim_feeds(toks: &mut Vec<Tok>) {
    while toks.first() == Some(&Tok::Feed) {
        toks.remove(0);
    }
    while toks.last() == Some(&Tok::Feed) {
        toks.pop();
    }
}

/// A word a capital or the case rules leave alone.
fn kept_as_is(word: &str, rules: &Rules<'_>) -> bool {
    is_token(word) || rules.is_term(parts(word).core)
}

/// Step 2 and 3: whole-word fillers go, with one comma or full stop after
/// them; a removed filler that began with a capital gives the next word a
/// capital.
fn without_fillers(toks: Vec<Tok>, fillers: &[String]) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::new();
    let mut capital = false;
    for t in toks {
        let Tok::Word(w) = &t else {
            out.push(t);
            continue;
        };
        let p = parts(w);
        let core = p.core;
        let shouted = core.chars().count() == 2 && core.chars().all(char::is_uppercase);
        let filler = p.lead.is_empty() && !shouted && fillers.contains(&fold(core));
        if !filler {
            let word = match capital {
                true => capitalise(w),
                false => w.clone(),
            };
            capital = false;
            out.push(Tok::Word(word));
            continue;
        }
        capital |= core.starts_with(char::is_uppercase);
        // Marks other than its own comma or full stop stay with the word
        // before.
        let rest = p.trail.strip_prefix([',', '.']).unwrap_or(p.trail);
        if let (false, Some(Tok::Word(before))) = (rest.is_empty(), out.last_mut()) {
            before.push_str(rest);
        }
    }
    out
}

/// Step 4: an alphabetic word said three or more times in a row is kept
/// once.
fn without_stutters(toks: Vec<Tok>) -> Vec<Tok> {
    let plain = |t: &Tok| {
        let w = t.word()?;
        let p = parts(w);
        let alphabetic = !p.core.is_empty() && p.core.chars().all(char::is_alphabetic);
        (alphabetic && p.lead.is_empty()).then(|| (fold(p.core), p.trail.is_empty()))
    };
    let mut out = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        let Some((word, _)) = plain(&toks[i]) else {
            out.push(toks[i].clone());
            i += 1;
            continue;
        };
        // The run: the same word, each but the last without a mark.
        let mut end = i + 1;
        while end < toks.len() && plain(&toks[end - 1]).is_some_and(|(_, bare)| bare) {
            match plain(&toks[end]) {
                Some((next, _)) if next == word => end += 1,
                _ => break,
            }
        }
        if end - i >= 3 {
            let first = toks[i].word().unwrap_or_default();
            let last = toks[end - 1].word().unwrap_or_default();
            out.push(Tok::Word(format!("{first}{}", parts(last).trail)));
        } else {
            out.extend(toks[i..end].iter().cloned());
        }
        i = end;
    }
    out
}

/// Step 5: a capital for the first word and each word after a sentence
/// mark or a line feed; in English `i` is `I`.
fn capitals(toks: &mut [Tok], rules: &Rules<'_>) {
    let english = rules.is("en");
    let mut start = true;
    for t in toks.iter_mut() {
        let Tok::Word(w) = t else {
            start = true;
            continue;
        };
        let core = fold(parts(w).core);
        let pronoun = english && (core == "i" || core.starts_with("i'"));
        if (start && !kept_as_is(w, rules)) || pronoun {
            *w = capitalise(w);
        }
        start = ends_sentence(w);
    }
}

/// Step 6: a full stop at the end, but not in `chat` when no sentence
/// mark is anywhere.
fn ending(toks: &mut [Tok], style: &Style) {
    let marked = toks.iter().filter_map(Tok::word).any(ends_sentence);
    let Some(Tok::Word(last)) = toks.iter_mut().rev().find(|t| t.word().is_some()) else {
        return;
    };
    if ends_sentence(last) || (*style == Style::Chat && !marked) {
        return;
    }
    let kept = last.trim_end_matches([',', ';', ':']).len();
    last.truncate(kept);
    last.push('.');
}

/// The tone (rule 7.24.4): `casual` drops one final full stop;
/// `very_casual` also writes each English sentence's first letter in
/// lower case, never the pronoun `I`.
fn tone(toks: &mut [Tok], rules: &Rules<'_>) {
    let tone = rules.tone.clone().unwrap_or(Tone::Formal);
    if !matches!(tone, Tone::Casual | Tone::VeryCasual) {
        return;
    }
    if let Some(Tok::Word(last)) = toks.iter_mut().rev().find(|t| t.word().is_some()) {
        if last.ends_with('.') && !last.ends_with("..") {
            last.pop();
        }
    }
    if tone != Tone::VeryCasual || !rules.is("en") {
        return;
    }
    let mut start = true;
    for t in toks.iter_mut() {
        let Tok::Word(w) = t else {
            start = true;
            continue;
        };
        let core = fold(parts(w).core);
        let pronoun = core == "i" || core.starts_with("i'");
        let unusual = parts(w).core.chars().skip(1).any(char::is_uppercase);
        if start && !pronoun && !unusual && !kept_as_is(w, rules) {
            *w = lower_first(w);
        }
        start = ends_sentence(w);
    }
}

/// Rule 7.24.2: after a greeting whose comma comes within five words, a
/// line feed follows the comma.
fn greeting(toks: &mut Vec<Tok>) {
    const OPENERS: &[&str] = &["hi", "hello", "hey", "dear"];
    const TIMES: &[&str] = &["morning", "afternoon", "evening"];
    let word = |i: usize| toks.get(i).and_then(Tok::word).map(|w| fold(parts(w).core));
    let opens = match word(0) {
        Some(w) if OPENERS.contains(&w.as_str()) => true,
        Some(w) if w == "good" => word(1).is_some_and(|w| TIMES.contains(&w.as_str())),
        _ => false,
    };
    if !opens {
        return;
    }
    let comma = toks
        .iter()
        .take(5)
        .position(|t| t.word().is_some_and(|w| w.ends_with(',')));
    if let Some(i) = comma {
        if toks.get(i + 1).is_some_and(|t| *t != Tok::Feed) {
            toks.insert(i + 1, Tok::Feed);
        }
    }
}

#[cfg(test)]
#[path = "polish_tests.rs"]
mod tests;
