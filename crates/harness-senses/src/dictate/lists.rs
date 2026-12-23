// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The word lists of the clean-up rules, by language.

/// Sounds people make while they think, by language. Standing alone they
/// are removed. A word that means something in the language is not here:
/// "um" and "er" are ordinary German words.
pub const FILLERS: &[(&str, &[&str])] = &[
    (
        "en",
        &[
            "um", "umm", "uhm", "uh", "uhh", "er", "erm", "hm", "hmm", "hmmm",
        ],
    ),
    ("es", &["eh", "ehh", "em", "ehm", "mmm", "hmm"]),
    ("fr", &["euh", "euhh", "heu", "hum", "hmm"]),
    ("de", &["äh", "ähm", "ähh", "öh", "öhm", "hm", "hmm"]),
];

/// Words that are said twice on purpose, by language. A language without
/// a row keeps every repeat: in many, saying a word twice is grammar.
pub const REAL_REPEATS: &[(&str, &[&str])] = &[
    (
        "en",
        &[
            "had", "that", "very", "really", "so", "no", "yes", "bye", "ha", "knock", "many",
            "far", "long", "now", "there", "again", "dot", "dash", "slash", "star", "blah", "you",
            "this", "was", "what", "will", "can", "have", "her", "it", "in", "on", "for", "do",
            "chop", "is",
        ],
    ),
    ("es", &["no", "sí", "muy", "casi", "ja", "poco"]),
    (
        "fr",
        &["nous", "vous", "non", "oui", "si", "très", "ha", "bla"],
    ),
    (
        "de",
        &[
            "die", "der", "das", "sie", "ihr", "nein", "ja", "sehr", "es", "so", "ha", "bla",
        ],
    ),
];

/// Words that are a slip when said twice even with a comma between.
/// Other words ("wait, wait", "I sent it to you, you know") may be meant.
pub(super) const SLIPS: &[(&str, &[&str])] = &[
    (
        "en",
        &[
            "a", "an", "the", "i", "i'm", "we", "he", "she", "they", "and", "but", "to", "of",
            "with", "if", "my", "our",
        ],
    ),
    (
        "es",
        &[
            "el", "la", "los", "las", "un", "una", "y", "de", "en", "que", "yo", "a",
        ],
    ),
    (
        "fr",
        &[
            "le", "la", "les", "un", "une", "et", "de", "je", "que", "il", "elle", "à",
        ],
    ),
    ("de", &["ein", "eine", "und", "ich", "wir", "zu", "mit"]),
];

/// Small words people say before they take something back.
pub(super) const LEAD_INS: &[&str] = &[
    "actually", "no", "oh", "ok", "okay", "sorry", "wait", "well",
];

/// Ends in a full stop without ending a sentence.
pub(super) const ABBREVIATIONS: &[&str] = &[
    "mr", "mrs", "ms", "dr", "prof", "st", "vs", "etc", "approx", "dept", "fig", "jr", "sr", "sra",
    "dra", "bzw", "ca", "nr", "str", "mme", "mlle",
];

pub(super) fn of(
    table: &[(&str, &'static [&'static str])],
    language: &str,
) -> Option<&'static [&'static str]> {
    table.iter().find(|(l, _)| *l == language).map(|(_, w)| *w)
}
