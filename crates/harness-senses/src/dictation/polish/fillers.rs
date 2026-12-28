// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The filler words, in two tiers (rule 7.20.3): sounds that are fillers
//! in any language, and words that are fillers only in one language and
//! ordinary words in others ("um" is a German word).

use super::Rules;

/// Fillers in any language.
pub(super) const UNIVERSAL: &[&str] = &[
    "uh", "uhm", "umm", "uhh", "uhhh", "ehh", "ehm", "ahm", "hmm", "hm", "mmm",
];

/// Fillers that need the language's evidence.
pub(super) const BY_LANGUAGE: &[(&str, &[&str])] = &[
    ("en", &["um", "ah", "eh", "er", "erm"]),
    ("de", &["äh", "ähm"]),
    ("fr", &["euh"]),
];

/// The fillers that apply: the person's own list, or the universal tier
/// and, in `full`, the tier of the language the evidence names.
pub(super) fn active(rules: &Rules<'_>, full: bool) -> Vec<String> {
    if let Some(own) = rules.fillers {
        return own.iter().map(|w| w.to_lowercase()).collect();
    }
    let mut words: Vec<String> = UNIVERSAL.iter().map(|w| (*w).to_owned()).collect();
    let language = rules.language();
    let gated = BY_LANGUAGE
        .iter()
        .filter(|(l, _)| full && language.as_deref() == Some(*l));
    words.extend(gated.flat_map(|(_, w)| w.iter().map(|w| (*w).to_owned())));
    words
}
