// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Spacing and the first letter's case for the place the text goes (rule
//! 7.23), from one character on either side of the cursor. What is around
//! the cursor is never logged.

use super::tokens::lower_first;
use super::{unspaced, Rules};
use crate::words::parts;
use harness_core::capture::Style;

/// What is around the cursor. Never logged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FitContext {
    /// The character before the cursor, when readable.
    pub before: Option<char>,
    /// The character after the cursor (after the selection), when readable.
    pub after: Option<char>,
    /// Text is selected and would be replaced.
    pub selection: bool,
}

const CLOSING: &[char] = &[')', ']', '}', '"', '\'', '\u{201d}', '\u{2019}', '»'];
const PUNCTUATION: &[char] = &['.', ',', ';', ':', '!', '?'];
const SENTENCE: &[char] = &['.', '!', '?', '…', '。', '！', '？'];

/// Spacing and first-letter case for the insertion point (rule 7.23).
/// Nothing in `literal`.
pub fn fit(text: &str, ctx: &FitContext, rules: &Rules<'_>) -> String {
    if rules.style == Style::Literal || text.is_empty() {
        return text.to_owned();
    }
    let mut out = text.to_owned();
    let first = text.chars().next().unwrap_or(' ');
    match ctx.before {
        Some(b) if !ctx.selection => {
            if continues(b) && lowers(text, rules) {
                out = lower_first(&out);
            }
            let wants = b.is_alphanumeric() || PUNCTUATION.contains(&b) || CLOSING.contains(&b);
            let starts =
                first.is_whitespace() || PUNCTUATION.contains(&first) || CLOSING.contains(&first);
            if wants && !starts && !(unspaced(b) && unspaced(first)) {
                out.insert(0, ' ');
            }
        }
        _ => {}
    }
    if let Some(a) = ctx.after {
        let ends = a.is_alphanumeric() || SENTENCE.contains(&a);
        if ends && out.ends_with('.') && !out.ends_with("..") {
            out.pop();
        }
        if a.is_alphanumeric() {
            out.push(' ');
        }
    } else if ctx.before.is_none() {
        let last = out.chars().last().unwrap_or(' ');
        if !last.is_whitespace() && !unspaced(last) {
            out.push(' ');
        }
    }
    out
}

/// The text goes on a clause: its first word may lose its capital.
fn continues(before: char) -> bool {
    matches!(before, ',' | ';' | ':')
}

/// Whether the first word may be lower-cased: not a term, not a word with
/// a capital inside or all in capitals, not the English `I`, never in
/// German.
fn lowers(text: &str, rules: &Rules<'_>) -> bool {
    let word = text.split_whitespace().next().unwrap_or_default();
    let core = parts(word).core;
    let inner = core.chars().skip(1).any(char::is_uppercase);
    let pronoun = rules.is("en") && (core == "I" || core.starts_with("I'"));
    !rules.is_term(core) && !inner && !pronoun && !rules.is("de")
}

#[cfg(test)]
#[path = "fit_tests.rs"]
mod tests;
