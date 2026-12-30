// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A capture's segments as one text (rule 7.11).

/// One text from a capture's segments, in the order given (rule 7.11.2):
/// each trimmed, empty ones skipped, neighbours joined by one space unless
/// the character on either side is [`unspaced`].
pub fn join(segments: &[&str]) -> String {
    let mut out = String::new();
    for text in segments.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let last = out.chars().last();
        let first = text.chars().next();
        if last.is_some_and(|l| !unspaced(l) && !first.is_some_and(unspaced)) {
            out.push(' ');
        }
        out.push_str(text);
    }
    out
}

/// True for a character of a script written without spaces (rule
/// 7.11.3): Han, Hiragana, Katakana, Bopomofo, Thai, Lao, Khmer, Myanmar,
/// and the blocks U+3000 to U+303F and U+FF00 to U+FFEF.
pub fn unspaced(c: char) -> bool {
    matches!(c,
        '\u{0e00}'..='\u{0eff}'      // Thai, Lao
        | '\u{1000}'..='\u{109f}'    // Myanmar
        | '\u{1780}'..='\u{17ff}'    // Khmer
        | '\u{2e80}'..='\u{2fdf}'    // Han radicals
        | '\u{3000}'..='\u{303f}'    // CJK marks
        | '\u{3040}'..='\u{30ff}'    // Hiragana, Katakana
        | '\u{3100}'..='\u{312f}'    // Bopomofo
        | '\u{31a0}'..='\u{31ff}'    // Bopomofo, Katakana extended
        | '\u{3400}'..='\u{4dbf}'    // Han extension A
        | '\u{4e00}'..='\u{9fff}'    // Han
        | '\u{f900}'..='\u{faff}'    // Han compatibility
        | '\u{ff00}'..='\u{ffef}'    // Full and half width forms
        | '\u{20000}'..='\u{3134f}') // Han extensions
}

#[cfg(test)]
#[path = "join_tests.rs"]
mod tests;
