// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The microphone hearing the speakers (rule AUD-18): a microphone segment
//! that the computer's own sound explains is dropped.

use crate::words::{fold, parts};
use std::collections::BTreeSet;

/// At most this share of a microphone segment's sound the computer's
/// sound does not explain, and it is echo.
pub const ECHO_LOCAL_MAX: u8 = 20;
/// At least this share, and it is the person.
pub const OWN_LOCAL_MIN: u8 = 50;
/// The text rule's window around a microphone segment, in milliseconds.
pub const WINDOW_MS: u64 = 2_500;
/// The text rule drops at this similarity, in thousandths.
pub const SIMILAR: u16 = 600;

/// What the signal says of a microphone segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Signal {
    /// Echo: dropped.
    Echo,
    /// The person: kept.
    Own,
    /// The text decides.
    Unsure,
}

/// The signal rule, from `local` (AUD-18.2).
pub(super) fn signal(local: Option<u8>) -> Signal {
    match local {
        Some(l) if l <= ECHO_LOCAL_MAX => Signal::Echo,
        Some(l) if l >= OWN_LOCAL_MIN => Signal::Own,
        _ => Signal::Unsure,
    }
}

fn words(text: &str) -> Vec<String> {
    let w = text.split_whitespace().map(|t| fold(parts(t).core));
    w.filter(|w| !w.is_empty()).collect()
}

/// How many words `text` has, for the text rule.
pub(super) fn word_count(text: &str) -> usize {
    words(text).len()
}

/// The share, in thousandths, of `a`'s word bigrams that occur in `b`
/// (lower case, no marks). 0 when `a` has no bigram.
pub fn similarity(a: &str, b: &str) -> u16 {
    let (a, b) = (words(a), words(b));
    let pairs = |w: &[String]| -> Vec<(String, String)> {
        w.windows(2).map(|p| (p[0].clone(), p[1].clone())).collect()
    };
    let mine = pairs(&a);
    if mine.is_empty() {
        return 0;
    }
    let theirs: BTreeSet<(String, String)> = pairs(&b).into_iter().collect();
    let hits = mine.iter().filter(|p| theirs.contains(*p)).count();
    (hits * 1_000 / mine.len()) as u16
}
