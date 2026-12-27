// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Secrets withheld from results: private key blocks, keys of a known
//! shape, and values assigned to names that say they are secret. A result
//! that took in outside content passes through [`redact`] before it is
//! recorded, so a key found on a page or in a command's output never
//! reaches the model, the log or a request. The person's own files are
//! left as they are ([`KEEP`]).

/// What replaces a secret.
pub const WITHHELD: &str = "[secret withheld]";
/// Beginnings of well-known keys. A match needs 20 or more of
/// `[A-Za-z0-9_-]` after it and no letter or digit before it.
pub const PREFIXES: &[&str] = &[
    "sk-", "pk-", "rk-", "ghp_", "gho_", "ghs_", "xoxb-", "xoxp-", "AKIA", "AIza", "glpat-", "hf_",
];
/// Words that make an assigned name a secret, compared without case.
pub const SECRET_WORDS: &[&str] = &["KEY", "SECRET", "TOKEN", "PASSWORD", "PASSWD", "CREDENTIAL"];
/// Tools whose results are never redacted: the person's own files.
pub const KEEP: &[&str] = &[
    "read_file",
    "search_files",
    "edit_file",
    "patch_files",
    "result_read",
];
/// The most of one line that is scanned, in bytes.
pub const LINE_SCAN_MAX: usize = 65_536;
/// The most lines a private key block runs to without its end line.
pub const BLOCK_MAX: usize = 200;

const TAIL_MIN: usize = 20;
const VALUE_MIN: usize = 8;
const NAME_MAX: usize = 64;

fn key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn begins_block(line: &str) -> bool {
    line.contains("-----BEGIN ") && line.contains("PRIVATE KEY-----")
}

fn ends_block(line: &str) -> bool {
    line.contains("-----END ") && line.contains("PRIVATE KEY-----")
}

/// Whether a name says it holds a secret.
pub fn secret_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    SECRET_WORDS.iter().any(|w| upper.contains(w))
}

/// Whether `value`, assigned to `name`, is withheld: the name says it is
/// secret, and the value is 8 characters or more and does not start like
/// a reference (`$`, `~`, `/`, `<`, `[`). Text (`NAME=value`) and JSON
/// fields (`"name": "value"`) are judged alike.
pub fn assigned_secret(name: &str, value: &str) -> bool {
    secret_name(name)
        && value.chars().count() >= VALUE_MIN
        && !value.starts_with(['$', '~', '/', '<', '['])
}

/// The text with secrets replaced, and how many were replaced.
pub fn redact(text: &str) -> (String, u32) {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut count = 0;
    let mut i = 0;
    while i < lines.len() {
        if begins_block(lines[i]) {
            let rest = &lines[i + 1..];
            let end = rest.iter().take(BLOCK_MAX).position(|l| ends_block(l));
            let skip = end.map_or(rest.len().min(BLOCK_MAX), |e| e + 1);
            out.push(WITHHELD.to_owned());
            count += 1;
            i += 1 + skip;
            continue;
        }
        let (line, n) = redact_line(lines[i]);
        out.push(line);
        count += n;
        i += 1;
    }
    (out.join("\n"), count)
}

/// One line: keys and assigned values, left to right.
fn redact_line(line: &str) -> (String, u32) {
    let mut cut = line.len().min(LINE_SCAN_MAX);
    while !line.is_char_boundary(cut) {
        cut -= 1;
    }
    let (scan, rest) = line.split_at(cut);
    let mut out = String::with_capacity(line.len());
    let mut count = 0;
    let mut at = 0;
    let mut prev: Option<char> = None;
    while at < scan.len() {
        let here = &scan[at..];
        if let Some(len) = key_at(here, prev) {
            out.push_str(WITHHELD);
            count += 1;
            at += len;
            prev = Some(']');
            continue;
        }
        if let Some((keep, len)) = assigned_at(here, prev) {
            out.push_str(&here[..keep]);
            out.push_str(WITHHELD);
            count += 1;
            at += len;
            prev = Some(']');
            continue;
        }
        let c = here.chars().next().unwrap_or(' ');
        out.push(c);
        at += c.len_utf8();
        prev = Some(c);
    }
    out.push_str(rest);
    (out, count)
}

/// The length of a key of a known shape at the start of `s`.
fn key_at(s: &str, prev: Option<char>) -> Option<usize> {
    if prev.is_some_and(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let p = PREFIXES.iter().find(|p| s.starts_with(**p))?;
    let tail = s[p.len()..].chars().take_while(|c| key_char(*c)).count();
    (tail >= TAIL_MIN).then_some(p.len() + tail)
}

/// For `NAME=value` or `NAME: value` at the start of `s` (the name may
/// stand in quotes): the bytes kept before the value, and the length up to
/// the value's end.
fn assigned_at(s: &str, prev: Option<char>) -> Option<(usize, usize)> {
    if prev.is_some_and(name_char) {
        return None;
    }
    let name_len = s.chars().take_while(|c| name_char(*c)).count();
    if name_len == 0 || name_len > NAME_MAX || !secret_name(&s[..name_len]) {
        return None;
    }
    let mut at = name_len;
    if prev == Some('"') && s[at..].starts_with('"') {
        at += 1;
    }
    let sep = s[at..].chars().next()?;
    if sep != '=' && sep != ':' {
        return None;
    }
    at += 1;
    at += s[at..].chars().take_while(|c| *c == ' ').count();
    let quote = s[at..].chars().next().filter(|c| *c == '"' || *c == '\'');
    if let Some(q) = quote {
        at += q.len_utf8();
    }
    let value: String = s[at..]
        .chars()
        .take_while(|c| !c.is_whitespace() && Some(*c) != quote)
        .collect();
    if !assigned_secret(&s[..name_len], &value) {
        return None;
    }
    Some((at, at + value.len()))
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;
