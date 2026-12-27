// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Safe text for the person and the model.
//!
//! Characters that change how a command is shown without being seen
//! themselves: terminal controls (escape, carriage return, backspace and
//! the rest), text-direction marks and invisible format characters. A
//! command that holds one could show the person something other than
//! what runs, so the shell kit refuses it before any approval, and so is
//! a `path`; text from outside on an approval card shows it as an escape.
//!
//! Newlines and tabs are ordinary, and so are U+FE0E and U+FE0F, which
//! only choose how an emoji is drawn. The joiners U+200C and U+200D, the
//! other variation selectors and the tag characters are refused although
//! some scripts, joined emoji and flags use them: each can hide text, and
//! the refusal says how to write the character as an escape instead.
//! Text written right to left without any mark, and combining marks, can
//! still change how nearby text looks; that is left to how the approval
//! is drawn.

/// Whether `c` is hidden or changes how the text around it is shown.
pub fn is_hidden(c: char) -> bool {
    if c == '\n' || c == '\t' {
        return false;
    }
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{061C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0D}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{13430}'..='\u{1343F}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

/// The first hidden character in `text`, with its place counted in
/// characters from 1.
pub fn first_hidden(text: &str) -> Option<(usize, char)> {
    text.chars()
        .enumerate()
        .find(|(_, c)| is_hidden(*c))
        .map(|(i, c)| (i + 1, c))
}

/// The text with every hidden character written as `\u{XXXX}` (upper-case
/// hex without leading zeros), and whether anything changed. Line feeds
/// and tabs are kept.
pub fn escape_hidden(text: &str) -> (String, bool) {
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    for c in text.chars() {
        if is_hidden(c) {
            out.push_str(&format!("\\u{{{:X}}}", c as u32));
            changed = true;
        } else {
            out.push(c);
        }
    }
    (out, changed)
}

/// One line of at most `max` characters: hidden and control characters
/// (line feeds and tabs included) become spaces, runs of spaces fold to
/// one, and the ends are trimmed.
pub fn one_line(text: &str, max: usize) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in text.chars() {
        let blank = c.is_whitespace() || is_hidden(c) || c.is_control();
        if blank {
            space = !out.is_empty();
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(c);
    }
    out.chars()
        .take(max)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_text_has_nothing_hidden() {
        for s in [
            "ls -la",
            "echo 'a\tb'\nmake",
            "printf '\\033[2K'",
            "écrire ü 名前 🙂 ❤\u{FE0F}",
        ] {
            assert_eq!(first_hidden(s), None, "{s:?}");
        }
    }

    #[test]
    fn controls_and_marks_are_found_where_they_are() {
        let rows = [
            ("echo safe \u{1b}[2K\u{1b}[1Grm -rf ~", 11, '\u{1b}'),
            ("echo safe\rrm -rf ~", 10, '\r'),
            ("echo ab\u{8}\u{8}rm", 8, '\u{8}'),
            ("ls \u{202E}txt.hs", 4, '\u{202E}'),
            ("ls \u{2066}x\u{2069}", 4, '\u{2066}'),
            ("rm\u{200B} x", 3, '\u{200B}'),
            ("x\u{FEFF}", 2, '\u{FEFF}'),
            ("a\u{85}b", 2, '\u{85}'),
            ("a\u{7f}", 2, '\u{7f}'),
            ("a\u{E0041}", 2, '\u{E0041}'),
            ("a\u{2028}b", 2, '\u{2028}'),
            ("a\u{0}b", 2, '\u{0}'),
        ];
        for (s, at, c) in rows {
            assert_eq!(first_hidden(s), Some((at, c)), "{s:?}");
        }
    }

    // T-PRM-06-1
    #[test]
    fn outside_text_shows_hidden_characters_as_escapes() {
        let (text, changed) = escape_hidden("Pay\u{200B}ments");
        assert_eq!(text, "Pay\\u{200B}ments");
        assert!(changed);
        assert_eq!(escape_hidden("a\tb\nc"), ("a\tb\nc".to_owned(), false));
        assert_eq!(escape_hidden("\u{1b}x").0, "\\u{1B}x");
    }

    #[test]
    fn one_line_folds_and_cuts() {
        assert_eq!(one_line("  a\n\n b\u{202E}c\t ", 500), "a b c");
        assert_eq!(one_line(&"a".repeat(800), 500).len(), 500);
        assert_eq!(one_line("ab cd", 3), "ab");
        assert_eq!(one_line(" \n ", 10), "");
    }
}
