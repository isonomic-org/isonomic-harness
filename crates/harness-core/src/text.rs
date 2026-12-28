// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Text as memory, session search and instruction files compare it:
//! folded, cut into words, checked for characters that do not show, and
//! dates in UTC.

use crate::ids::Millis;

/// The base letter of each of U+00C0 to U+017F after lowercasing; `.`
/// keeps the letter as it is (no base letter, such as `æ` or `ß`).
const BASES: &[u8; 192] = b"aaaaaa.ceeeeiiii.nooooo..uuuuy..aaaaaa.ceeeeiiii.nooooo..uuuuy.y\
aaaaaaccccccccdd..eeeeeeeeeegggggggghh..iiiiiiiii...jjkk.llllll.\
...nnnnnn...oooooo..rrrrrrsssssssstttt..uuuuuuuuuuuuwwyyyzzzzzz.";

fn base(c: char) -> char {
    let cp = c as u32;
    if (0xC0..0x180).contains(&cp) {
        let b = BASES[(cp - 0xC0) as usize];
        if b != b'.' {
            return b as char;
        }
    }
    c
}

/// `text` for comparing: lowercase (`char::to_lowercase`), the letters
/// U+00C0 to U+017F as their base letter, combining marks U+0300 to
/// U+036F dropped, every run of whitespace as one space, trimmed.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if ('\u{300}'..='\u{36f}').contains(&c) {
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.extend(c.to_lowercase().map(base));
    }
    out
}

/// The ASCII character a lookalike stands for: the full-width forms
/// U+FF01 to U+FF5E, the ideographic space, full stops and colons, the
/// Cyrillic and Greek letters drawn like a Latin one, and the small
/// capitals (`ᴅ` reads as `d`). Any other character is itself.
pub fn plain_char(c: char) -> char {
    let cp = c as u32;
    if (0xFF01..=0xFF5E).contains(&cp) {
        return char::from_u32(cp - 0xFEE0).unwrap_or(c);
    }
    match c {
        '\u{3000}' => ' ',
        '\u{3002}' | '\u{ff61}' | '\u{fe52}' => '.',
        '\u{fe13}' | '\u{fe55}' | '\u{a789}' | '\u{2236}' => ':',
        '\u{2018}' | '\u{2019}' | '\u{02bc}' => '\'',
        _ => LOOKALIKES
            .iter()
            .find(|(from, _)| *from == c)
            .map_or(c, |(_, to)| *to),
    }
}

/// Cyrillic and Greek letters that are drawn like a Latin letter, and
/// the small capitals.
const LOOKALIKES: &[(char, char)] = &[
    ('\u{430}', 'a'),
    ('\u{435}', 'e'),
    ('\u{43e}', 'o'),
    ('\u{440}', 'p'),
    ('\u{441}', 'c'),
    ('\u{443}', 'y'),
    ('\u{445}', 'x'),
    ('\u{455}', 's'),
    ('\u{456}', 'i'),
    ('\u{458}', 'j'),
    ('\u{4bb}', 'h'),
    ('\u{501}', 'd'),
    ('\u{4cf}', 'l'),
    ('\u{410}', 'A'),
    ('\u{412}', 'B'),
    ('\u{415}', 'E'),
    ('\u{41a}', 'K'),
    ('\u{41c}', 'M'),
    ('\u{41d}', 'H'),
    ('\u{41e}', 'O'),
    ('\u{420}', 'P'),
    ('\u{421}', 'C'),
    ('\u{422}', 'T'),
    ('\u{423}', 'Y'),
    ('\u{425}', 'X'),
    ('\u{405}', 'S'),
    ('\u{406}', 'I'),
    ('\u{408}', 'J'),
    ('\u{3b1}', 'a'),
    ('\u{3bf}', 'o'),
    ('\u{3c1}', 'p'),
    ('\u{3bd}', 'v'),
    ('\u{3b9}', 'i'),
    ('\u{3ba}', 'k'),
    ('\u{3c5}', 'u'),
    ('\u{391}', 'A'),
    ('\u{392}', 'B'),
    ('\u{395}', 'E'),
    ('\u{396}', 'Z'),
    ('\u{397}', 'H'),
    ('\u{399}', 'I'),
    ('\u{39a}', 'K'),
    ('\u{39c}', 'M'),
    ('\u{39d}', 'N'),
    ('\u{39f}', 'O'),
    ('\u{3a1}', 'P'),
    ('\u{3a4}', 'T'),
    ('\u{3a5}', 'Y'),
    ('\u{3a7}', 'X'),
    ('\u{1d00}', 'a'),
    ('\u{299}', 'b'),
    ('\u{1d04}', 'c'),
    ('\u{1d05}', 'd'),
    ('\u{1d07}', 'e'),
    ('\u{a730}', 'f'),
    ('\u{262}', 'g'),
    ('\u{29c}', 'h'),
    ('\u{26a}', 'i'),
    ('\u{1d0a}', 'j'),
    ('\u{1d0b}', 'k'),
    ('\u{29f}', 'l'),
    ('\u{1d0d}', 'm'),
    ('\u{274}', 'n'),
    ('\u{1d0f}', 'o'),
    ('\u{1d18}', 'p'),
    ('\u{a7af}', 'q'),
    ('\u{280}', 'r'),
    ('\u{a731}', 's'),
    ('\u{1d1b}', 't'),
    ('\u{1d1c}', 'u'),
    ('\u{1d20}', 'v'),
    ('\u{1d21}', 'w'),
    ('\u{28f}', 'y'),
    ('\u{1d22}', 'z'),
];

/// `text` with each lookalike as the ASCII character it stands for
/// ([`plain_char`]), for the checks that look for a shape: a full-width
/// or Cyrillic `password:` reads as `password:`. Comparing keeps
/// [`fold`], which leaves these letters as they are.
pub fn plain(text: &str) -> String {
    text.chars().map(plain_char).collect()
}

/// The words of `text`: maximal runs of letters and digits, each folded.
pub fn words(text: &str) -> Vec<String> {
    fold(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether `c` shows on screen or is a line break or a tab. False for
/// U+0000 to U+001F except U+000A and U+0009, U+007F to U+009F, U+00AD,
/// U+200B to U+200F, U+202A to U+202E, U+2060 to U+2064, U+2066 to
/// U+2069, U+FEFF, U+E0000 to U+E007F and the Hangul fillers U+115F,
/// U+1160, U+3164 and U+FFA0.
pub fn shows(c: char) -> bool {
    !matches!(c,
        '\u{0}'..='\u{8}'
        | '\u{b}'..='\u{1f}'
        | '\u{7f}'..='\u{9f}'
        | '\u{ad}'
        | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{2064}'
        | '\u{2066}'..='\u{2069}'
        | '\u{feff}'
        | '\u{e0000}'..='\u{e007f}'
        | '\u{115f}'
        | '\u{1160}'
        | '\u{3164}'
        | '\u{ffa0}')
}

/// Whether `c` is in a script written without spaces between words
/// (U+3040 to U+30FF, U+3400 to U+9FFF, U+AC00 to U+D7AF, U+0E00 to
/// U+0E7F): such a word is matched inside a run, not as a whole word.
pub fn unspaced(c: char) -> bool {
    matches!(c,
        '\u{3040}'..='\u{30ff}'
        | '\u{3400}'..='\u{9fff}'
        | '\u{ac00}'..='\u{d7af}'
        | '\u{e00}'..='\u{e7f}')
}

/// Days since 1970-01-01 as (year, month, day), proleptic Gregorian.
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

const DAY: i64 = 86_400_000;

/// `at` as `YYYY-MM-DD`, in UTC.
pub fn utc_day(at: Millis) -> String {
    let (y, m, d) = civil((at as i64).div_euclid(DAY));
    format!("{y:04}-{m:02}-{d:02}")
}

/// `at` as `YYYY-MM-DD HH:MM`, in UTC.
pub fn utc_minute(at: Millis) -> String {
    let minute = (at as i64).rem_euclid(DAY) / 60_000;
    format!("{} {:02}:{:02}", utc_day(at), minute / 60, minute % 60)
}

/// At most `max` bytes of `s` from its start, cut back to a character
/// boundary.
pub fn prefix(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut at = max;
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    &s[..at]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_lowers_strips_marks_and_spacing() {
        assert_eq!(fold("  Café  CRÈME\tbrûlée "), "cafe creme brulee");
        // A combining acute after a plain e.
        assert_eq!(fold("Cafe\u{301}"), "cafe");
        assert_eq!(fold("Straße Æble Łódź"), "straße æble łodz");
        assert_eq!(fold(""), "");
    }

    #[test]
    fn words_are_runs_of_letters_and_digits() {
        assert_eq!(
            words("I prefer: metric-units, 24h!"),
            ["i", "prefer", "metric", "units", "24h"]
        );
        assert!(words("... --- !!!").is_empty());
    }

    #[test]
    fn shows_leaves_out_hidden_characters() {
        for c in ['a', ' ', '\n', '\t', 'é', '日'] {
            assert!(shows(c), "{c:?}");
        }
        for c in [
            '\u{0}',
            '\r',
            '\u{7f}',
            '\u{ad}',
            '\u{200b}',
            '\u{202e}',
            '\u{2066}',
            '\u{feff}',
            '\u{e0041}',
        ] {
            assert!(!shows(c), "{c:?}");
        }
    }

    #[test]
    fn the_two_date_forms() {
        assert_eq!(utc_day(0), "1970-01-01");
        assert_eq!(utc_minute(0), "1970-01-01 00:00");
        // 2026-12-03 21:14 UTC.
        assert_eq!(utc_minute(1_796_332_440_000), "2026-12-03 21:14");
        assert_eq!(utc_day(1_796_332_440_000), "2026-12-03");
        assert_eq!(utc_day(951_782_400_000), "2000-02-29");
    }

    #[test]
    fn prefix_keeps_whole_characters() {
        assert_eq!(prefix("héllo", 2), "h");
        assert_eq!(prefix("abc", 10), "abc");
    }
}
