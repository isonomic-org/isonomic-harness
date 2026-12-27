// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Secret-shaped strings in addresses and queries (`docs/kits-web.md`,
//! rule 12): a key with a short prefix, a signed token in three dotted
//! parts, a private key block, and a long value seen in the session's
//! private tool results under a credential-named query parameter. None is
//! sent: the tool refuses the call before anyone is asked. Pure functions.

use std::collections::VecDeque;

/// The most private values kept for one session; the oldest goes first.
pub const MAX_VALUES: usize = 512;
/// The shortest and longest value kept.
const VALUE_MIN: usize = 32;
const VALUE_MAX: usize = 512;

/// Long values seen in a session's private tool results: the last 512.
#[derive(Clone, Debug, Default)]
pub struct PrivateValues {
    values: VecDeque<String>,
}

fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// The runs of `text` made of `keep` characters, with their start.
fn runs(text: &str, keep: fn(char) -> bool) -> impl Iterator<Item = (usize, &str)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        match (keep(c) && i < text.len(), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push((s, &text[s..i]));
                start = None;
            }
            _ => {}
        }
    }
    out.into_iter()
}

impl PrivateValues {
    /// Keep every run of 32 to 512 characters of `[A-Za-z0-9_-]` in `text`
    /// that holds a letter and a digit.
    pub fn learn(&mut self, text: &str) {
        for (_, run) in runs(text, token_char) {
            let fits = (VALUE_MIN..=VALUE_MAX).contains(&run.len());
            let mixed = run.bytes().any(|b| b.is_ascii_alphabetic())
                && run.bytes().any(|b| b.is_ascii_digit());
            if fits && mixed && !self.holds(run) {
                if self.values.len() == MAX_VALUES {
                    self.values.pop_front();
                }
                self.values.push_back(run.to_owned());
            }
        }
    }

    /// Whether `value` was seen.
    pub fn holds(&self, value: &str) -> bool {
        self.values.iter().any(|v| v == value)
    }

    /// How many values are kept.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether none is kept.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

/// `text` with every `%XX` decoded once; bad bytes become U+FFFD.
pub fn percent_decoded(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut i = 0;
    while i < b.len() {
        match (
            b[i],
            b.get(i + 1).copied().and_then(hex),
            b.get(i + 2).copied().and_then(hex),
        ) {
            (b'%', Some(h), Some(l)) => {
                out.push(h * 16 + l);
                i += 3;
            }
            (c, _, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Rule 12.2 (a): 2 to 6 lower-case letters, `-` or `_`, then at least
/// 20 letters and digits holding a digit, a lower-case and an upper-case
/// letter.
fn prefixed_key(text: &str) -> bool {
    let b = text.as_bytes();
    let alnum = |c: u8| c.is_ascii_alphanumeric();
    for start in 0..b.len() {
        if start > 0 && b[start - 1].is_ascii_lowercase() {
            continue;
        }
        let letters = b[start..]
            .iter()
            .take_while(|c| c.is_ascii_lowercase())
            .count();
        for n in 2..=letters.min(6) {
            let sep = start + n;
            if !matches!(b.get(sep), Some(b'-' | b'_')) {
                continue;
            }
            let body: &[u8] = &b[sep + 1..];
            let len = body.iter().take_while(|c| alnum(**c)).count();
            let body = &body[..len];
            let has = |f: fn(&u8) -> bool| body.iter().any(f);
            if len >= 20
                && has(u8::is_ascii_digit)
                && has(u8::is_ascii_lowercase)
                && has(u8::is_ascii_uppercase)
            {
                return true;
            }
        }
    }
    false
}

/// Rule 12.2 (b): three runs of `[A-Za-z0-9_-]`, each at least 10 long,
/// joined by dots, the first starting `eyJ`.
fn signed_token(text: &str) -> bool {
    let keep = |c: char| token_char(c) || c == '.';
    runs(text, keep).any(|(_, run)| {
        let parts: Vec<&str> = run.split('.').collect();
        parts
            .windows(3)
            .any(|w| w[0].starts_with("eyJ") && w.iter().all(|p| p.len() >= 10))
    })
}

/// Rule 12.2 (c): `-----BEGIN` followed within 40 bytes by `PRIVATE KEY`.
fn key_block(text: &str) -> bool {
    text.match_indices("-----BEGIN").any(|(i, _)| {
        let rest = &text.as_bytes()[i..];
        let window = &rest[..rest.len().min(10 + 40 + "PRIVATE KEY".len())];
        window.windows(11).any(|w| w == b"PRIVATE KEY")
    })
}

/// The `(name, value)` pairs of an address's query, as written.
fn query_pairs(url: &str) -> Vec<(&str, &str)> {
    let Some((_, query)) = url.split_once('?') else {
        return Vec::new();
    };
    let query = query.split('#').next().unwrap_or("");
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| p.split_once('=').unwrap_or((p, "")))
        .collect()
}

/// Whether a query parameter name is credential-like: lower-cased, it
/// equals or ends with `key`, `token`, `secret`, `password`, `passwd`,
/// `auth`, `signature` or `sig`.
pub fn credential_name(name: &str) -> bool {
    let name = percent_decoded(name).to_ascii_lowercase();
    const ENDS: [&str; 8] = [
        "key",
        "token",
        "secret",
        "password",
        "passwd",
        "auth",
        "signature",
        "sig",
    ];
    ENDS.iter().any(|e| name.ends_with(e))
}

/// Whether an address or a query carries a secret-shaped string. Looks at
/// the text as written and percent-decoded once.
pub fn carries_secret(text: &str, private: &PrivateValues) -> bool {
    let decoded = percent_decoded(text);
    for t in [text, decoded.as_str()] {
        if prefixed_key(t) || signed_token(t) || key_block(t) {
            return true;
        }
    }
    query_pairs(text).into_iter().any(|(name, value)| {
        let decoded = percent_decoded(value);
        credential_name(name)
            && [value, decoded.as_str()]
                .iter()
                .any(|v| v.len() >= VALUE_MIN && private.holds(v))
    })
}

/// The address with the value of every credential-named query parameter
/// replaced by `<hidden>`.
pub fn hide_credentials(url: &str) -> String {
    let Some((base, rest)) = url.split_once('?') else {
        return url.to_owned();
    };
    let (query, fragment) = match rest.split_once('#') {
        Some((q, f)) => (q, Some(f)),
        None => (rest, None),
    };
    let pairs: Vec<String> = query
        .split('&')
        .map(|p| match p.split_once('=') {
            Some((name, v)) if credential_name(name) && !v.is_empty() => format!("{name}=<hidden>"),
            _ => p.to_owned(),
        })
        .collect();
    let mut out = format!("{base}?{}", pairs.join("&"));
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_shapes_and_the_private_values() {
        let none = PrivateValues::default();
        let jwt = "https://a.example/?t=eyJhbGciOiJIUzI1.eyJzdWIiOiIxMjM0.SflKxwRJSMeKKF2QT4";
        assert!(carries_secret(jwt, &none));
        let pem = "-----BEGIN RSA PRIVATE KEY-----";
        assert!(carries_secret(pem, &none));
        assert!(!carries_secret("https://a.example/a-plain-path?x=1", &none));
        let mut seen = PrivateValues::default();
        seen.learn("your code is 9f8e7d6c5b4a39281706f5e4d3c2b1a09f8e, keep it");
        assert_eq!(seen.len(), 1);
        let url = "https://c.example/?token=9f8e7d6c5b4a39281706f5e4d3c2b1a09f8e";
        assert!(carries_secret(url, &seen));
        assert!(!carries_secret(&url.replace("token", "q"), &seen));
        assert_eq!(
            hide_credentials("https://a.example/?api_key=x&q=1#f"),
            "https://a.example/?api_key=<hidden>&q=1#f"
        );
    }
}
