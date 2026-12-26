// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Long text in parts. A part ends after a line where it can, and inside
//! a line only when the line alone is over the budget. The parts, put
//! end to end, are the text: no gap and no overlap.

/// Cut `text` into parts of at most `budget` bytes each (at least one
/// character). An empty text is one empty part.
pub fn parts(text: &str, budget: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while rest.len() > budget {
        let mut end = budget;
        while end > 0 && !rest.is_char_boundary(end) {
            end -= 1;
        }
        if end == 0 {
            end = rest.chars().next().map_or(rest.len(), char::len_utf8);
        }
        let cut = match rest[..end].rfind('\n') {
            Some(i) => i + 1,
            None => end,
        };
        let (head, tail) = rest.split_at(cut);
        out.push(head);
        rest = tail;
    }
    if !rest.is_empty() || out.is_empty() {
        out.push(rest);
    }
    out
}

/// `text` cut to at most `max` bytes, on a character, with `…` when cut.
pub fn clip(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max.saturating_sub('…'.len_utf8());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

/// One part of a long text, picked by its number from 1, and the line
/// that says where the reader is: empty for a text in one part.
pub struct Part<'a> {
    /// The part's text.
    pub text: &'a str,
    /// `Part 2 of 3. Go on with part = 3.`, or empty.
    pub line: String,
    /// Its number, from 1.
    pub number: usize,
    /// How many parts there are.
    pub of: usize,
}

/// Part `wanted` (from 1; none means the first) of `text` cut to
/// `budget`, or how many parts there are when `wanted` is past the end.
pub fn pick(text: &str, budget: usize, wanted: Option<usize>) -> Result<Part<'_>, usize> {
    let all = parts(text, budget);
    let n = wanted.unwrap_or(1);
    let Some(part) = n.checked_sub(1).and_then(|i| all.get(i)) else {
        return Err(all.len());
    };
    let line = match (all.len(), n == all.len()) {
        (1, _) => String::new(),
        (of, true) => format!("Part {n} of {of}, the last.\n"),
        (of, false) => format!("Part {n} of {of}. Go on with part = {}.\n", n + 1),
    };
    Ok(Part {
        text: part,
        line,
        number: n,
        of: all.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_cover_the_text_with_no_gap_and_no_overlap() {
        let texts = [
            "",
            "one line",
            "a\nbb\nccc\ndddd\n",
            "no newline at all but quite long, longer than any budget here",
            "é\u{1F600}é\u{1F600}\n\u{1F600}\u{1F600}\u{1F600}",
            "\n\n\n\n",
        ];
        for text in texts {
            for budget in 1..40 {
                let got = parts(text, budget);
                assert_eq!(got.concat(), text);
                for p in &got {
                    let one_char = p.chars().count() == 1;
                    assert!(p.len() <= budget || one_char, "{p:?} over {budget}");
                    assert!(!p.is_empty() || text.is_empty());
                }
            }
        }
    }

    #[test]
    fn a_part_ends_after_a_line_where_it_can() {
        assert_eq!(parts("ab\ncd\nef\n", 7), ["ab\ncd\n", "ef\n"]);
        assert_eq!(parts("abcdefgh\nij", 4), ["abcd", "efgh", "\nij"]);
    }

    #[test]
    fn a_part_says_where_to_go_on() {
        let text = "ab\ncd\nef\n";
        assert_eq!(
            pick(text, 100, None).map(|p| p.line).ok(),
            Some(String::new())
        );
        let first = pick(text, 3, None).ok().unwrap();
        assert_eq!(
            (first.text, first.line.as_str()),
            ("ab\n", "Part 1 of 3. Go on with part = 2.\n")
        );
        let last = pick(text, 3, Some(3)).ok().unwrap();
        assert_eq!(
            (last.text, last.line.as_str()),
            ("ef\n", "Part 3 of 3, the last.\n")
        );
        assert_eq!(pick(text, 3, Some(4)).err(), Some(3));
        assert_eq!(pick(text, 3, Some(0)).err(), Some(3));
    }

    #[test]
    fn clip_cuts_on_a_character() {
        assert_eq!(clip("short", 10), "short");
        assert_eq!(clip("ééééé", 6), "é…");
        assert!(clip("abcdefghij", 6).len() <= 6);
    }
}
