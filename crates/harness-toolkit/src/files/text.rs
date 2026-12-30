// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Small text helpers for the files tools' results: clipping, dates,
//! numbers, the byte order mark, line ending styles, and a buffer that
//! never passes the result cap.

/// At most `max` bytes of `s`, cut at a character boundary, marked when cut.
pub(crate) fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let mut at = max.saturating_sub(3);
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    format!("{}...", &s[..at])
}

/// A UTC date and minute, like `2026-11-28 06:04`, from epoch milliseconds.
pub fn date(ms: i64) -> String {
    harness_core::text::utc_minute(ms.max(0) as u64)
}

/// A count with `,` between thousands, like `67,108,864`.
pub(crate) fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The UTF-8 byte order mark as a character.
pub(crate) const MARK: char = '\u{FEFF}';

/// `text` without a leading byte order mark.
pub(crate) fn strip_mark(text: &str) -> &str {
    text.strip_prefix(MARK).unwrap_or(text)
}

/// Whether a file's first bytes say its lines end in CRLF: more `\r\n`
/// pairs than `\n` alone in its first 4,096 bytes.
pub(crate) fn crlf_style(head: &str) -> bool {
    let mut end = head.len().min(4096);
    while !head.is_char_boundary(end) {
        end -= 1;
    }
    let bytes = &head.as_bytes()[..end];
    let (mut pairs, mut lone) = (0, 0);
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'\n' {
            match i > 0 && bytes[i - 1] == b'\r' {
                true => pairs += 1,
                false => lone += 1,
            }
        }
    }
    pairs > lone
}

/// `text` with every `\n` not after `\r` made `\r\n`.
pub(crate) fn to_crlf(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 16);
    let mut prev = '\0';
    for c in text.chars() {
        if c == '\n' && prev != '\r' {
            out.push('\r');
        }
        out.push(c);
        prev = c;
    }
    out
}

/// Lines into a result that never passes its cap. `room` is held back for
/// the closing line.
pub(crate) struct Out {
    pub(crate) buf: String,
    cap: usize,
}

impl Out {
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            buf: String::new(),
            cap,
        }
    }

    /// Add `line` if it fits with `room` bytes still free.
    pub(crate) fn add(&mut self, line: &str, room: usize) -> bool {
        if self.buf.len() + line.len() + room > self.cap {
            return false;
        }
        self.buf.push_str(line);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_clips() {
        assert_eq!(date(0), "1970-01-01 00:00");
        assert_eq!(date(1_794_646_800_000), "2026-11-14 09:00");
        assert_eq!(date(951_782_399_000), "2000-02-28 23:59");
        assert_eq!(clip("héllo wörld", 8), "héll...");
        assert_eq!(clip("short", 8), "short");
        let mut out = Out::new(10);
        assert!(out.add("12345", 5));
        assert!(!out.add("6", 5));
        assert_eq!(out.buf, "12345");
        assert_eq!(thousands(67_108_864), "67,108,864");
        assert_eq!(thousands(999), "999");
        assert!(crlf_style("a\r\nb\r\nc\n") && !crlf_style("a\nb\r\n"));
        assert_eq!(to_crlf("a\nb\r\nc"), "a\r\nb\r\nc");
        assert_eq!(strip_mark("\u{FEFF}a"), "a");
    }
}
