// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hiding secret shapes in text read from the screen (rule LIV-07): a
//! hand-written scanner, no pattern engine. It runs before a text is
//! hashed, cut, kept or logged.

/// What replaces a hidden value.
pub const HIDDEN: &str = "[hidden]";

/// Replace every secret shape with [`HIDDEN`]: a private key block first,
/// then keys and tokens in one pass from the left, then card numbers.
/// Returns the new text and the number of replacements. Repeats until
/// nothing more is found, so `redact(&redact(t).0).1 == 0`.
pub fn redact(text: &str) -> (String, u32) {
    let mut out = text.to_owned();
    let mut count = 0;
    loop {
        let (keyless, a) = key_blocks(&out);
        let (tokenless, b) = tokens(&keyless);
        let (cardless, c) = cards(&tokenless);
        out = cardless;
        if a + b + c == 0 {
            return (out, count);
        }
        count += a + b + c;
    }
}

/// From a line that opens a private key through the line that closes it,
/// or the end of the text: one line.
fn key_blocks(text: &str) -> (String, u32) {
    let opens = |l: &str| l.contains("-----BEGIN") && l.contains("PRIVATE KEY-----");
    let closes = |l: &str| l.contains("-----END") && l.contains("PRIVATE KEY-----");
    let mut out: Vec<&str> = Vec::new();
    let mut inside = false;
    let mut count = 0;
    for line in text.split('\n') {
        if inside {
            inside = !closes(line);
        } else if opens(line) {
            out.push(HIDDEN);
            count += 1;
            inside = !closes(line.split("-----BEGIN").nth(1).unwrap_or_default());
        } else {
            out.push(line);
        }
    }
    (out.join("\n"), count)
}

fn word(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

/// How many characters from the start of `s` are in the class.
fn run(s: &str, class: impl Fn(char) -> bool) -> usize {
    s.chars().take_while(|c| class(*c)).count()
}

/// The length in bytes of a token shape at the start of `s`, and for
/// `Bearer` the bytes of the word and its spaces, which stay.
fn token_at(s: &str) -> Option<(usize, usize)> {
    let key = |c: char| word(c) || c == '_' || c == '-';
    if let Some(rest) = s.strip_prefix("sk-") {
        let n = run(rest, key);
        return (n >= 16).then_some((3 + n, 0));
    }
    if let Some(rest) = s.strip_prefix("gh") {
        let mut chars = rest.chars();
        if matches!(chars.next(), Some('p' | 'o' | 'u' | 's' | 'r')) && chars.next() == Some('_') {
            let n = run(&rest[2..], word);
            return (n >= 20).then_some((4 + n, 0));
        }
        return None;
    }
    if let Some(rest) = s.strip_prefix("AKIA") {
        let n = run(rest, |c| c.is_ascii_uppercase() || c.is_ascii_digit());
        return (n == 16).then_some((20, 0));
    }
    if let Some(rest) = s.strip_prefix("xox") {
        let mut chars = rest.chars();
        if matches!(chars.next(), Some('b' | 'a' | 'p' | 'r' | 's')) && chars.next() == Some('-') {
            let n = run(&rest[2..], |c| word(c) || c == '-');
            return (n >= 10).then_some((5 + n, 0));
        }
        return None;
    }
    if let Some(rest) = s.strip_prefix("Bearer") {
        let gap = run(rest, |c| c == ' ');
        let tok = |c: char| word(c) || "._~+/=-".contains(c);
        let n = run(&rest[gap..], tok);
        return (gap > 0 && n >= 20).then_some((6 + gap + n, 6 + gap));
    }
    if s.starts_with("eyJ") {
        let part = |c: char| word(c) || c == '_' || c == '-';
        let mut at = 0;
        for i in 0..3 {
            let n = run(&s[at..], part);
            if n < 4 {
                return None;
            }
            at += n;
            if i < 2 {
                if !s[at..].starts_with('.') {
                    return None;
                }
                at += 1;
            }
        }
        return Some((at, 0));
    }
    None
}

/// Keys and tokens, in one pass from the left.
fn tokens(text: &str) -> (String, u32) {
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let starts = !out.chars().next_back().is_some_and(word);
        if starts {
            if let Some((len, keep)) = token_at(rest) {
                out.push_str(&rest[..keep]);
                out.push_str(HIDDEN);
                count += 1;
                at += len;
                continue;
            }
        }
        let c = rest.chars().next().unwrap_or(' ');
        out.push(c);
        at += c.len_utf8();
    }
    (out, count)
}

/// Whether the digits pass the card check sum.
fn luhn(digits: &[u32]) -> bool {
    let sum: u32 = (digits.iter().rev().enumerate())
        .map(|(i, d)| match i % 2 {
            1 if *d * 2 > 9 => *d * 2 - 9,
            1 => *d * 2,
            _ => *d,
        })
        .sum();
    sum % 10 == 0
}

/// A run of digits with at most one space or hyphen between neighbours at
/// the start of `s`: its length in bytes and its digits.
fn digit_run(s: &str) -> (usize, Vec<u32>) {
    let b = s.as_bytes();
    let mut digits = Vec::new();
    let mut i = 0;
    let mut end = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            digits.push(u32::from(b[i] - b'0'));
            i += 1;
            end = i;
        } else if (b[i] == b' ' || b[i] == b'-') && i + 1 < b.len() && b[i + 1].is_ascii_digit() {
            if i == 0 || !b[i - 1].is_ascii_digit() {
                break;
            }
            i += 1;
        } else {
            break;
        }
    }
    (end, digits)
}

/// Card numbers: 13 to 19 digits that pass the check sum.
fn cards(text: &str) -> (String, u32) {
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let starts = !out.chars().next_back().is_some_and(word);
        if rest.as_bytes()[0].is_ascii_digit() {
            let (len, digits) = digit_run(rest);
            if starts && (13..=19).contains(&digits.len()) && luhn(&digits) {
                out.push_str(HIDDEN);
                count += 1;
            } else {
                out.push_str(&rest[..len]);
            }
            at += len;
            continue;
        }
        let c = rest.chars().next().unwrap_or(' ');
        out.push(c);
        at += c.len_utf8();
    }
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_shape_is_hidden_and_its_neighbours_kept() {
        let cases = [
            ("a sk-abcdefghijklmnop1234 b", "a [hidden] b"),
            ("ghp_abcdefghijklmnopqrst1", "[hidden]"),
            ("xoxb-1234567890-abc", "[hidden]"),
            ("Bearer  abcdefghijklmnopqrstuvwxyz", "Bearer  [hidden]"),
            ("t eyJhbGci.eyJzdWIi.c2lnbmF0 u", "t [hidden] u"),
            ("ask-abcdefghijklmnop1234", "ask-abcdefghijklmnop1234"),
            ("AKIAABCDEFGHIJKLMNOPQ", "AKIAABCDEFGHIJKLMNOPQ"),
            ("4111-1111-1111-1111", "[hidden]"),
        ];
        for (text, want) in cases {
            assert_eq!(redact(text).0, want, "{text}");
        }
        let key = "a\n-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----\nb";
        assert_eq!(redact(key), ("a\n[hidden]\nb".into(), 1));
        let open = "x\n-----BEGIN PRIVATE KEY-----\nMIIE";
        assert_eq!(redact(open).0, "x\n[hidden]");
    }
}
