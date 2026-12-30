// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A rough code of how a word sounds (rule 7.26.3): the first letter,
//! then each later letter's class, repeats folded.

/// The class of a letter; `None` for vowels and the letters that make no
/// class.
fn class(c: char) -> Option<char> {
    match c {
        'b' | 'f' | 'p' | 'v' => Some('1'),
        'c' | 'g' | 'j' | 'k' | 'q' | 's' | 'x' | 'z' => Some('2'),
        'd' | 't' => Some('3'),
        'l' => Some('4'),
        'm' | 'n' => Some('5'),
        'r' => Some('6'),
        _ => None,
    }
}

/// The sound code of a key of lower-case letters.
pub(super) fn code(key: &str) -> String {
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::from(first);
    let mut last = class(first);
    for c in chars {
        let now = class(c);
        if let (Some(n), true) = (now, now != last) {
            out.push(n);
        }
        last = now;
    }
    out
}
