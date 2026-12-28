// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fake's text field: its text, the cursor and a selection.

/// A text field: `ab|cd` has the cursor after `b`; `ab[xy]cd` has `xy`
/// selected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Field {
    text: Vec<char>,
    start: usize,
    end: usize,
}

impl Field {
    /// Read a field written as `ab|cd` or `ab[xy]cd`. Without a marker the
    /// cursor is at the end.
    pub(super) fn parse(s: &str) -> Field {
        let mut text = Vec::new();
        let (mut start, mut end) = (None, None);
        for c in s.chars() {
            match c {
                '|' => {
                    start = Some(text.len());
                    end = start;
                }
                '[' => start = Some(text.len()),
                ']' => end = Some(text.len()),
                c => text.push(c),
            }
        }
        let start = start.unwrap_or(text.len());
        let end = end.unwrap_or(start).max(start);
        Field { text, start, end }
    }

    /// The text with the cursor or the selection marked.
    pub(super) fn render(&self) -> String {
        let mut out: String = self.text[..self.start].iter().collect();
        if self.start == self.end {
            out.push('|');
        } else {
            out.push('[');
            out.extend(&self.text[self.start..self.end]);
            out.push(']');
        }
        out.extend(&self.text[self.end..]);
        out
    }

    /// Replace the selection (or insert at the cursor) with `s`.
    pub(super) fn insert(&mut self, s: &str) {
        let chars: Vec<char> = s.chars().collect();
        let n = chars.len();
        self.text.splice(self.start..self.end, chars);
        self.start += n;
        self.end = self.start;
    }

    pub(super) fn before(&self) -> Option<char> {
        self.start.checked_sub(1).map(|i| self.text[i])
    }

    pub(super) fn after(&self) -> Option<char> {
        self.text.get(self.end).copied()
    }

    pub(super) fn selection(&self) -> bool {
        self.start != self.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_insert_render() {
        let mut f = Field::parse("ab|cd");
        assert_eq!((f.before(), f.after()), (Some('b'), Some('c')));
        f.insert("XY");
        assert_eq!(f.render(), "abXY|cd");
        let mut f = Field::parse("ab[xy]cd");
        assert!(f.selection());
        assert_eq!(f.after(), Some('c'));
        f.insert("Q");
        assert_eq!(f.render(), "abQ|cd");
        assert_eq!(Field::parse("pw").render(), "pw|");
        assert_eq!(Field::parse("|").before(), None);
    }
}
