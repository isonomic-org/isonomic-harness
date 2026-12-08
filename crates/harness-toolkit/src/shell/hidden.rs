// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Characters that change how a command is shown without being seen
//! themselves: terminal controls (escape, carriage return, backspace and
//! the rest), text-direction marks and invisible format characters. A
//! command that holds one could show the person something other than
//! what runs, so it is refused before any approval, and so is a `path`.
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

/// The refusal text for a `field` that holds `c` at character `at`.
pub fn refusal(field: &str, at: usize, c: char) -> String {
    format!(
        "The {field} holds U+{:04X} at character {at}, a character that is not shown or that changes how it is shown, so the person could not see what runs. Leave it out, or write it as an escape the command reads, such as printf '\\033'.",
        c as u32
    )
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
}
