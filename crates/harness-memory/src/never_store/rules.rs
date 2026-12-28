// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The plan's two broad rules beside the format detectors: any long
//! mixed run is key material, and a credential is any name of one
//! followed by `:` or `=` and a value, or a sign-in inside a link.

use harness_core::text::fold;

/// A line with `-----BEGIN` and `PRIVATE KEY`; a run of 20 or more
/// non-space characters starting `sk-`, `pk-` or `eyJ`; or a run of 32
/// or more of `A-Z a-z 0-9 + / _ = -` with at least two of a lowercase
/// letter, an uppercase letter and a digit.
pub(super) fn key_material(text: &str) -> bool {
    if text
        .lines()
        .any(|l| l.contains("-----BEGIN") && l.contains("PRIVATE KEY"))
    {
        return true;
    }
    let prefixed = text
        .split_whitespace()
        .any(|run| run.len() >= 20 && ["sk-", "pk-", "eyJ"].iter().any(|p| run.starts_with(p)));
    let key_char = |c: char| c.is_ascii_alphanumeric() || "+/_=-".contains(c);
    prefixed
        || text.split(|c: char| !key_char(c)).any(|run| {
            let has = |f: fn(&char) -> bool| run.chars().any(|c| f(&c));
            let kinds = [
                has(char::is_ascii_lowercase),
                has(char::is_ascii_uppercase),
                has(char::is_ascii_digit),
            ];
            run.len() >= 32 && kinds.iter().filter(|k| **k).count() >= 2
        })
}

const NAMES: &[&str] = &[
    "password",
    "passwd",
    "passcode",
    "passphrase",
    "pin",
    "secret",
    "token",
    "apikey",
    "api key",
];

/// A name of a credential as a whole word, then `:` or `=` and a value;
/// or `scheme://user:pass@` in a link.
pub(super) fn credential(text: &str) -> bool {
    let folded = fold(text);
    let named = NAMES.iter().any(|name| {
        folded.match_indices(name).any(|(at, _)| {
            let before = folded[..at].chars().next_back();
            if before.is_some_and(char::is_alphanumeric) {
                return false;
            }
            let rest = folded[at + name.len()..].trim_start();
            let Some(rest) = rest.strip_prefix([':', '=']) else {
                return false;
            };
            rest.trim_start()
                .chars()
                .next()
                .is_some_and(|c| !c.is_whitespace())
        })
    });
    named
        || text
            .match_indices("://")
            .any(|(at, _)| userinfo(&text[at + 3..]))
}

/// `user:pass@` at the start of what follows `://`.
fn userinfo(rest: &str) -> bool {
    let user_end = rest
        .find(|c: char| c == '/' || c == '@' || c == ':' || c.is_whitespace())
        .unwrap_or(rest.len());
    if user_end == 0 || !rest[user_end..].starts_with(':') {
        return false;
    }
    let pass = &rest[user_end + 1..];
    let pass_end = pass
        .find(|c: char| c == '/' || c.is_whitespace() || c == '@')
        .unwrap_or(pass.len());
    pass_end > 0 && pass[pass_end..].starts_with('@')
}
