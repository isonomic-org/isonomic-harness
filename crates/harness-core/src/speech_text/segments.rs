// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Speech text cut into segments a voice reads one after another: each
//! ends after the first pause at which it has reached its target length,
//! and none is longer than its limit.

use super::{pausing, weight};

/// A half-open byte range on character boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRange {
    /// The first byte.
    pub start: usize,
    /// The byte after the last.
    pub end: usize,
}

/// Where segments end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SegmentRule {
    /// The spoken length a segment reaches before it ends at a pause.
    pub target_ms: u64,
    /// The most characters a segment holds.
    pub max_characters: usize,
}

impl Default for SegmentRule {
    /// 30 seconds, 300 characters.
    fn default() -> Self {
        Self {
            target_ms: 30_000,
            max_characters: 300,
        }
    }
}

/// A segment cut with no pause inside it ends this many characters in.
const HARD_CUT: usize = 100;

/// Cut speech text into segments that cover it without gap or overlap.
pub fn segments(text: &str, rule: &SegmentRule) -> Vec<TextRange> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let n = chars.len();
    let byte = |i: usize| chars.get(i).map_or(text.len(), |(b, _)| *b);
    let next = |i: usize| chars.get(i + 1).map(|(_, c)| *c);
    let max = rule.max_characters.max(1);
    let mut out = Vec::new();
    let mut start = 0;
    while start < n {
        let mut spent = 0;
        let mut last_pause = None;
        let mut end = n;
        for (i, &(_, c)) in chars.iter().enumerate().skip(start) {
            if i - start == max {
                end = last_pause.unwrap_or(start + HARD_CUT.min(max));
                break;
            }
            spent += weight(c, next(i));
            let pause = c == '\n' || (pausing(c) && next(i).is_none_or(char::is_whitespace));
            if pause {
                last_pause = Some(i + 1);
                if spent >= rule.target_ms {
                    end = i + 1;
                    break;
                }
            }
        }
        out.push(TextRange {
            start: byte(start),
            end: byte(end),
        });
        start = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech_text::speech_estimate_ms;

    fn check(text: &str, rule: &SegmentRule) {
        let all = segments(text, rule);
        let mut at = 0;
        for (k, r) in all.iter().enumerate() {
            assert_eq!(r.start, at, "contiguous");
            assert!(r.end > r.start, "not empty");
            let piece = &text[r.start..r.end];
            assert!(piece.chars().count() <= rule.max_characters);
            if k + 1 < all.len() {
                let last = piece.chars().last().unwrap();
                let at_pause = last == '\n' || pausing(last);
                let cut = piece.chars().count() == HARD_CUT;
                assert!(at_pause || cut, "{piece:?}");
            }
            at = r.end;
        }
        assert_eq!(at, text.len());
    }

    // T-KIT-16-3
    #[test]
    fn segments_cover_the_text_without_gaps_or_overlap() {
        let rule = SegmentRule::default();
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let alphabet = ["a", "b", " ", ". ", "漢", "!", "\n", "x", "3", "。", "é"];
        for len in [0, 1, 50, 299, 300, 301, 2_000, 20_000] {
            let mut text = String::new();
            while text.chars().count() < len {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                text.push_str(alphabet[(seed % alphabet.len() as u64) as usize]);
            }
            check(&text, &rule);
        }
        check(&"a".repeat(1_000), &rule);
    }

    #[test]
    fn a_segment_ends_at_the_first_pause_past_its_target() {
        let rule = SegmentRule {
            target_ms: 1_000,
            max_characters: 300,
        };
        let text = "Short one. This sentence is long enough to pass it. Tail";
        let all = segments(text, &rule);
        let first = &text[all[0].start..all[0].end];
        assert!(first.ends_with("it."), "{first}");
        assert!(speech_estimate_ms(first) >= 1_000);
    }
}
