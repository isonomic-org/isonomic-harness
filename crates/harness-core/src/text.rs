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
/// U+2069, U+FEFF and U+E0000 to U+E007F.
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
        | '\u{e0000}'..='\u{e007f}')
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
