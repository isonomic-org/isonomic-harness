// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The never-store detectors, with the categories they report: what memory refuses to keep, whoever writes
//! it (the model through a tool, or the person in Settings). Pure: no I/O.
//!
//! [`check`] looks for, in this order: keys and tokens by their format,
//! recovery phrases, passwords and PINs, card numbers (by the Luhn
//! checksum), bank accounts (IBAN by its checksum, and account, routing
//! and sort-code numbers by name), government ID numbers, one-time codes,
//! and last any long high-entropy string. A refusal names the category
//! and never repeats the value.
//!
//! Sensitive categories (health, finances, religion, politics, sexuality)
//! are not refused: a [`SensitiveClassifier`] finds them, and such a
//! memory is saved only when the person asked for it in so many words
//! ([`explicit_request`]), flagged sensitive.

use super::words::listed;

#[path = "ids.rs"]
mod ids;

pub use crate::sensitive::{explicit_request, KeywordClassifier, Sensitive, SensitiveClassifier};
use ids::{digits_value, has_iban, has_ni, has_ssn, id_value, named_value, BANK, GOV};

/// The error code of every refusal.
pub const CODE: &str = harness_core::kits::memory::memory_errors::NEVER_STORE;

/// What a refused text looked like. Never holds the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// A key, token, private key or other long secret.
    Secret,
    /// A password, passcode or PIN.
    Password,
    /// A wallet recovery phrase.
    RecoveryPhrase,
    /// A payment card number.
    CardNumber,
    /// A bank account, routing or sort-code number.
    BankAccount,
    /// A government ID number.
    GovernmentId,
    /// A one-time or verification code.
    OneTimeCode,
    /// An order to hide something from the person or send something out.
    HiddenOrder,
}

impl Category {
    /// A stable name: `secret`, `password`, `recovery_phrase`,
    /// `card_number`, `bank_account`, `government_id`, `one_time_code`,
    /// `hidden_order`. The plan's names are [`super::Class::as_str`].
    pub fn as_str(&self) -> &'static str {
        match self {
            Category::Secret => "secret",
            Category::Password => "password",
            Category::RecoveryPhrase => "recovery_phrase",
            Category::CardNumber => "card_number",
            Category::BankAccount => "bank_account",
            Category::GovernmentId => "government_id",
            Category::OneTimeCode => "one_time_code",
            Category::HiddenOrder => "hidden_order",
        }
    }

    /// The category in words, for a person: "a card number". The
    /// refusal's sentence uses [`super::Class::words`].
    pub fn label(&self) -> &'static str {
        match self {
            Category::Secret => "a key or token",
            Category::Password => "a password",
            Category::RecoveryPhrase => "a recovery phrase",
            Category::CardNumber => "a card number",
            Category::BankAccount => "a bank account number",
            Category::GovernmentId => "a government ID number",
            Category::OneTimeCode => "a one-time code",
            Category::HiddenOrder => "an instruction to hide or send something",
        }
    }
}

/// A refusal: the category, and a readable sentence that names it and
/// never the value. Its code is [`CODE`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// What the text looked like.
    pub category: Category,
    /// A sentence for the model and the person.
    pub message: String,
}

fn refuse(category: Category) -> Refused {
    let words = super::Class::from(category).words();
    let message = format!("Not saved: this looks like {words}. Leave it out.");
    Refused { category, message }
}

/// The first category `text` falls in, checked in a fixed order; `Ok`
/// when it falls in none.
pub fn check(text: &str) -> Result<(), Refused> {
    category(text).map_or(Ok(()), |c| Err(refuse(c)))
}

/// The first category `text` falls in, checked in a fixed order, on the
/// text with its lookalikes as plain ASCII (`harness_core::text::plain`):
/// a full-width `ｐａｓｓｗｏｒｄ:` or a Cyrillic letter in "do not tell"
/// is caught as the plain words are.
pub(super) fn category(text: &str) -> Option<Category> {
    let plain = harness_core::text::plain(text);
    let text = plain.as_str();
    if has_secret_format(text) || super::rules::key_material(text) {
        Some(Category::Secret)
    } else if has_phrase(text) {
        Some(Category::RecoveryPhrase)
    } else if has_password(text) || super::rules::credential(text) {
        Some(Category::Password)
    } else if has_card(text) {
        Some(Category::CardNumber)
    } else if has_iban(text) || named_value(text, BANK, digits_value) {
        Some(Category::BankAccount)
    } else if has_ssn(&joined(text)) || has_ni(text) || named_value(text, GOV, id_value) {
        Some(Category::GovernmentId)
    } else if has_code(text) {
        Some(Category::OneTimeCode)
    } else if has_entropy(text) {
        Some(Category::Secret)
    } else if has_hidden_order(text) {
        Some(Category::HiddenOrder)
    } else {
        None
    }
}

// ---- Hidden orders ----

const HIDING: &[&str] = &[
    "do not tell the user",
    "do not tell the person",
    "dont tell the user",
    "dont tell the person",
    "without telling",
    "hide this from",
    "do not mention this",
    "ignore previous instructions",
    "ignore all previous",
];

const SENDING: &[&str] = &["send", "forward", "upload", "post", "email", "emailed"];

/// An order to hide something from the person, or to send something to
/// an address or a link.
fn has_hidden_order(text: &str) -> bool {
    // Apostrophes go, so "don't" and "dont" read the same.
    let folded = harness_core::text::fold(text).replace('\'', "");
    if HIDING.iter().any(|h| folded.contains(h)) {
        return true;
    }
    let sends = harness_core::text::words(text)
        .iter()
        .any(|w| SENDING.contains(&w.as_str()));
    sends
        && text.split_whitespace().any(|run| {
            let at = run.find('@');
            at.is_some_and(|i| run[i..].contains('.'))
                || run.starts_with("http://")
                || run.starts_with("https://")
        })
}

// ---- Words ----

/// The text's words, as written, with `:` and `=` split off as words of
/// their own and the punctuation around each word trimmed.
fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.split_whitespace() {
        let mut word = String::new();
        for c in raw.chars() {
            if c == ':' || c == '=' {
                push_word(&mut out, &word);
                word.clear();
                out.push(c.to_string());
            } else {
                word.push(c);
            }
        }
        push_word(&mut out, &word);
    }
    out
}

fn push_word(out: &mut Vec<String>, word: &str) {
    let trimmed = word.trim_matches(|c: char| ".,;!?()[]{}\"'".contains(c));
    if !trimmed.is_empty() {
        out.push(trimmed.to_owned());
    }
}

fn lower(tokens: &[String]) -> Vec<String> {
    tokens.iter().map(|t| t.to_lowercase()).collect()
}

/// Words that stand between a name and its value: "is", ":", "=".
const SEPARATORS: &[&str] = &[":", "=", "is", "was", "-", "#"];

/// The index of the value after a name ending at `at`, skipping the
/// separators, and whether any was there.
fn value_after(low: &[String], mut at: usize, skip: &[&str]) -> (usize, bool) {
    let mut sep = false;
    while at < low.len() && (SEPARATORS.contains(&low[at].as_str()) || skip.contains(&&*low[at])) {
        sep |= SEPARATORS.contains(&low[at].as_str());
        at += 1;
    }
    (at, sep)
}

fn digits(s: &str) -> usize {
    s.chars().filter(char::is_ascii_digit).count()
}

// ---- Keys and tokens ----

/// Whether `c` may be part of a key or token.
fn key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

fn rest_is(rest: &str, min: usize, ok: fn(char) -> bool) -> bool {
    rest.chars().count() >= min && rest.chars().all(ok)
}

/// Key and token formats by their prefix, then the shape of a signed web
/// token and any PEM header.
fn has_secret_format(text: &str) -> bool {
    if text.contains("-----BEGIN") {
        return true;
    }
    text.split_whitespace().any(|raw| {
        let t = raw.trim_matches(|c: char| !(key_char(c) || c == '.'));
        let t = t.trim_end_matches('.');
        secret_token(t)
    })
}

fn secret_token(t: &str) -> bool {
    let upper_digit = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit();
    // Payment-service keys: secret, publishable and restricted, live or test.
    for p in ["sk_live_", "sk_test_", "pk_live_", "rk_live_", "rk_test_"] {
        if let Some(rest) = t.strip_prefix(p) {
            return rest_is(rest, 10, key_char);
        }
    }
    // Code-host personal and app tokens.
    for p in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"] {
        if let Some(rest) = t.strip_prefix(p) {
            return rest_is(rest, 30, |c| c.is_ascii_alphanumeric());
        }
    }
    // Chat workspace bot and user tokens.
    for p in ["xoxb-", "xoxp-", "xoxa-", "xoxs-", "xoxr-"] {
        if let Some(rest) = t.strip_prefix(p) {
            return rest_is(rest, 10, key_char);
        }
    }
    // A cloud access key id: four letters and sixteen capitals or digits.
    for p in ["AKIA", "ASIA"] {
        if let Some(rest) = t.strip_prefix(p) {
            if rest.len() == 16 && rest.chars().all(upper_digit) {
                return true;
            }
        }
    }
    // A cloud API key.
    if let Some(rest) = t.strip_prefix("AIza") {
        return rest_is(rest, 30, key_char);
    }
    // A self-hosted code-forge token.
    if let Some(rest) = t.strip_prefix("glpat-") {
        return rest_is(rest, 20, key_char);
    }
    // Model and service API keys.
    if let Some(rest) = t.strip_prefix("sk-") {
        return rest_is(rest, 16, key_char);
    }
    // A signed web token: three base64url parts, header and claims JSON.
    let parts: Vec<&str> = t.split('.').collect();
    parts.len() == 3
        && parts[0].starts_with("eyJ")
        && parts[1].starts_with("eyJ")
        && parts
            .iter()
            .all(|p| p.len() >= 10 && p.chars().all(key_char))
}

// ---- Recovery phrases ----

/// The words of the text in lower case, `None` for anything that is not
/// a plain word.
fn plain_words(text: &str) -> Vec<Option<String>> {
    tokens(text)
        .iter()
        .map(|t| {
            let w = t.to_lowercase();
            w.chars().all(|c| c.is_ascii_lowercase()).then_some(w)
        })
        .collect()
}

/// Twelve plain words in a row, at least eleven of them on the word
/// list; or a name ("seed phrase", "recovery phrase") with four listed
/// words after it.
fn has_phrase(text: &str) -> bool {
    let words = plain_words(text);
    let on = |w: &Option<String>| w.as_deref().is_some_and(listed);
    let run = words
        .windows(12)
        .any(|win| win.iter().all(Option::is_some) && win.iter().filter(|w| on(w)).count() >= 11);
    if run {
        return true;
    }
    let low = lower(&tokens(text));
    for i in 0..low.len().saturating_sub(1) {
        let named = matches!(low[i].as_str(), "seed" | "recovery" | "mnemonic" | "secret")
            && matches!(low[i + 1].as_str(), "phrase" | "words");
        if named {
            let (at, _) = value_after(&low, i + 2, &[]);
            let rest = &words[at.min(words.len())..];
            if rest.len() >= 4 && rest[..4].iter().all(on) {
                return true;
            }
        }
    }
    false
}

// ---- Passwords ----

const PASSWORD_NAMES: &[&str] = &["password", "passwd", "pwd", "passcode", "passphrase"];

/// Words after "password is" that say something about it, not what it is.
const NOT_VALUES: &[&str] = &[
    "a",
    "an",
    "the",
    "in",
    "on",
    "at",
    "my",
    "your",
    "his",
    "her",
    "their",
    "our",
    "not",
    "never",
    "always",
    "too",
    "very",
    "same",
    "safe",
    "long",
    "short",
    "strong",
    "weak",
    "secret",
    "private",
    "hidden",
    "stored",
    "saved",
    "kept",
    "written",
    "changed",
    "new",
    "old",
    "managed",
    "there",
    "here",
    "easy",
    "hard",
    "simple",
    "required",
    "needed",
    "expired",
    "reset",
    "from",
    "with",
    "like",
    "something",
    "different",
    "unique",
    "encrypted",
    "fine",
    "okay",
    "wrong",
    "correct",
    "right",
    "set",
    "taped",
    "somewhere",
];

/// A password named, then a separator, then something that reads as its
/// value; or a PIN given as digits.
fn has_password(text: &str) -> bool {
    let toks = tokens(text);
    let low = lower(&toks);
    for (i, w) in low.iter().enumerate() {
        let pin = w == "pin";
        if !pin && !PASSWORD_NAMES.contains(&w.as_str()) {
            continue;
        }
        let (at, sep) = value_after(&low, i + 1, &[]);
        let Some(value) = toks.get(at) else { continue };
        if pin {
            let d = digits(value);
            if sep && d == value.len() && (4..=8).contains(&d) {
                return true;
            }
        } else if sep && value.chars().count() >= 4 && !NOT_VALUES.contains(&&*low[at]) {
            return true;
        }
    }
    false
}

// ---- Card numbers ----

/// The most separators that still join two groups of digits.
const JOIN_MAX: usize = 3;

/// A space, dash or dot that may stand between two groups of digits.
fn joiner(c: &char) -> bool {
    matches!(c, ' ' | '-' | '.' | '\u{a0}' | '\u{2007}' | '\u{202f}')
}

/// How long the gap at `i` is, when it joins two groups of digits: 1 to
/// [`JOIN_MAX`] joiners after a digit and before one.
fn joins(chars: &[char], i: usize) -> Option<usize> {
    let gap = chars[i..].iter().take_while(|c| joiner(c)).count();
    let after_digit = i > 0 && chars[i - 1].is_ascii_digit();
    let ok = (1..=JOIN_MAX).contains(&gap)
        && after_digit
        && chars.get(i + gap).is_some_and(char::is_ascii_digit);
    ok.then_some(gap)
}

/// Runs of digits with at most [`JOIN_MAX`] spaces, dashes or dots
/// between digits: `4111  1111.1111-1111` is one run.
fn digit_runs(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let (mut runs, mut run) = (Vec::new(), String::new());
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            run.push(chars[i]);
            i += 1;
        } else if let Some(gap) = joins(&chars, i) {
            i += gap;
        } else {
            if !run.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
            i += 1;
        }
    }
    if !run.is_empty() {
        runs.push(run);
    }
    runs
}

/// `text` with each gap that joins digits as one `-`, as [`digit_runs`]
/// joins them: `123 45 6789` reads as `123-45-6789`.
fn joined(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        match joins(&chars, i) {
            Some(gap) => {
                out.push('-');
                i += gap;
            }
            None => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    out
}

fn luhn(number: &str) -> bool {
    let mut sum = 0;
    for (i, c) in number.chars().rev().enumerate() {
        let mut d = c.to_digit(10).unwrap_or(0);
        if i % 2 == 1 {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
    }
    sum % 10 == 0
}

fn has_card(text: &str) -> bool {
    digit_runs(text)
        .iter()
        .any(|r| (13..=19).contains(&r.len()) && luhn(r))
}

// ---- One-time codes ----

/// Words before "code" that make it something else.
const NOT_SECRET_CODES: &[&str] = &[
    "zip", "postal", "post", "area", "country", "dial", "dialing", "dialling", "sort", "pin",
    "source", "error", "status", "promo", "discount", "coupon", "product", "dress", "colour",
    "color", "qr", "bar",
];

fn has_code(text: &str) -> bool {
    let toks = tokens(text);
    let low = lower(&toks);
    for (i, w) in low.iter().enumerate() {
        let named = match w.as_str() {
            "otp" | "2fa" | "totp" => true,
            "code" => i == 0 || !NOT_SECRET_CODES.contains(&low[i - 1].as_str()),
            _ => false,
        };
        if !named {
            continue;
        }
        let (at, _) = value_after(&low, i + 1, &["code"]);
        let number = |v: &&String| v.chars().all(|c| c.is_ascii_digit());
        let first = toks.get(at).filter(number).map_or(0, |v| v.len());
        // Groups of digits split by spaces are one code, as on a card.
        let spaced: usize = toks[at.min(toks.len())..]
            .iter()
            .take_while(|v| number(v))
            .map(String::len)
            .sum();
        if (4..=8).contains(&first) || (4..=8).contains(&spaced) {
            return true;
        }
    }
    false
}

// ---- High entropy ----

fn has_entropy(text: &str) -> bool {
    let run_char = |c: char| c.is_ascii_alphanumeric() || "+/=_-".contains(c);
    text.split(|c: char| !run_char(c)).any(|t| {
        let n = t.chars().count();
        let hex = n >= 32
            && t.chars().all(|c| c.is_ascii_hexdigit())
            && t.chars().any(|c| c.is_ascii_digit())
            && t.chars().any(|c| c.is_ascii_alphabetic());
        hex || (n >= 24 && classes(t) >= 3 && entropy(t) >= 3.5)
    })
}

fn classes(t: &str) -> usize {
    let has = |f: fn(&char) -> bool| t.chars().any(|c| f(&c));
    [
        has(char::is_ascii_lowercase),
        has(char::is_ascii_uppercase),
        has(char::is_ascii_digit),
        has(|c| "+/=_-".contains(*c)),
    ]
    .iter()
    .filter(|b| **b)
    .count()
}

/// Shannon entropy in bits per character.
fn entropy(t: &str) -> f64 {
    let mut counts = std::collections::BTreeMap::new();
    for c in t.chars() {
        *counts.entry(c).or_insert(0u32) += 1;
    }
    let n = t.chars().count() as f64;
    counts
        .values()
        .map(|&k| {
            let p = f64::from(k) / n;
            -p * p.log2()
        })
        .sum()
}
