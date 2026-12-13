// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sensitive categories and the explicit request to remember.

use harness_core::future::{ready, BoxFuture};

/// The sensitive categories: saved only on an explicit request, and
/// flagged sensitive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sensitive {
    /// Physical or mental health.
    Health,
    /// Money: income, debt, savings.
    Finances,
    /// Religion or belief.
    Religion,
    /// Political views.
    Politics,
    /// Sexual orientation or gender identity.
    Sexuality,
}

impl Sensitive {
    /// A stable name: `health`, `finances`, `religion`, `politics`,
    /// `sexuality`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Sensitive::Health => "health",
            Sensitive::Finances => "finances",
            Sensitive::Religion => "religion",
            Sensitive::Politics => "politics",
            Sensitive::Sexuality => "sexuality",
        }
    }
}

/// Finds whether a text is in a sensitive category. The engine runs it on
/// its local model; [`KeywordClassifier`] is the fake.
pub trait SensitiveClassifier: Send + Sync {
    /// The category `text` is in, if any.
    fn classify<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Option<Sensitive>>;
}

/// A fake classifier for tests and the in-memory host: a short list of
/// words per category, matched whole and ignoring case. It misses much
/// that a model finds.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeywordClassifier;

const SENSITIVE_WORDS: &[(Sensitive, &[&str])] = &[
    (
        Sensitive::Health,
        &[
            "diabetes",
            "diabetic",
            "cancer",
            "depression",
            "depressed",
            "anxiety",
            "pregnant",
            "pregnancy",
            "hiv",
            "asthma",
            "medication",
            "therapy",
            "therapist",
            "diagnosis",
            "diagnosed",
            "illness",
            "adhd",
            "autism",
            "autistic",
            "epilepsy",
            "surgery",
            "allergy",
            "allergic",
            "disability",
            "disabled",
            "wheelchair",
        ],
    ),
    (
        Sensitive::Finances,
        &[
            "salary",
            "debt",
            "debts",
            "mortgage",
            "loan",
            "loans",
            "bankrupt",
            "bankruptcy",
            "income",
            "savings",
            "overdraft",
            "paycheck",
            "payslip",
            "wages",
        ],
    ),
    (
        Sensitive::Religion,
        &[
            "muslim",
            "christian",
            "jewish",
            "hindu",
            "buddhist",
            "catholic",
            "atheist",
            "religion",
            "religious",
            "church",
            "mosque",
            "synagogue",
            "temple",
            "pray",
            "prays",
        ],
    ),
    (
        Sensitive::Politics,
        &[
            "democrat",
            "republican",
            "conservative",
            "liberal",
            "socialist",
            "communist",
            "vote",
            "votes",
            "voted",
            "voting",
            "election",
            "political",
            "politics",
        ],
    ),
    (
        Sensitive::Sexuality,
        &[
            "gay",
            "lesbian",
            "bisexual",
            "transgender",
            "queer",
            "asexual",
            "sexuality",
            "nonbinary",
            "pansexual",
        ],
    ),
];

impl SensitiveClassifier for KeywordClassifier {
    fn classify<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Option<Sensitive>> {
        let words = word_list(text);
        let found = SENSITIVE_WORDS
            .iter()
            .find(|(_, list)| words.iter().any(|w| list.contains(&w.as_str())))
            .map(|(s, _)| *s);
        ready(found)
    }
}

/// Lower-case words of one sentence, apostrophes kept inside a word.
fn word_list(text: &str) -> Vec<String> {
    text.replace('\u{2019}', "'")
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .map(|w| w.trim_matches('\''))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Words after which a request is addressed to the assistant.
const ADDRESSING: &[&str] = &[
    "please", "pls", "you", "to", "also", "and", "so", "just", "always", "kindly", "do",
];

/// Phrases that ask to remember.
const ASKS: &[&[&str]] = &[
    &["remember"],
    &["memorize"],
    &["memorise"],
    &["don't", "forget"],
    &["dont", "forget"],
    &["do", "not", "forget"],
    &["keep", "in", "mind"],
    &["note", "that"],
    &["make", "a", "note"],
];

/// Whether an evidence span is an explicit request to remember: "please
/// remember that ...", "don't forget ...", "keep in mind ...", "note
/// that ...", at the start of a sentence or after a word that addresses
/// the assistant ("please", "you", "to"). "I remember ..." is not one.
pub fn explicit_request(span: &str) -> bool {
    span.split(['.', '!', '?', ';', ':', '\n']).any(|sentence| {
        let words = word_list(sentence);
        (0..words.len()).any(|i| {
            let addressed = i == 0 || ADDRESSING.contains(&words[i - 1].as_str());
            addressed
                && ASKS.iter().any(|ask| {
                    words.len() >= i + ask.len()
                        && words[i..i + ask.len()]
                            .iter()
                            .zip(ask.iter())
                            .all(|(w, a)| w == a)
                })
        })
    })
}
