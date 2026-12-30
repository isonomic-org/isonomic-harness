// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read aloud (KIT-16): a reply's markdown reduced to the text a voice
//! reads, how long reading it takes, and where to cut it into segments.
//! Playing it is the window's.

mod segments;

pub use segments::{segments, SegmentRule, TextRange};

/// A mark a voice pauses at, when white space or the end follows it.
pub(crate) fn pausing(c: char) -> bool {
    matches!(
        c,
        '.' | '!' | '?' | ';' | ':' | '。' | '！' | '？' | '；' | '：'
    )
}

/// An ideograph or a kana.
fn ideograph(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2FA1F)
}

/// What one character costs, in ms, given the one after it.
pub(crate) fn weight(c: char, next: Option<char>) -> u64 {
    if c.is_whitespace() {
        0
    } else if pausing(c) && next.is_none_or(char::is_whitespace) {
        300
    } else if ideograph(c) {
        200
    } else if c.is_alphabetic() {
        70
    } else {
        150
    }
}

/// Estimated spoken length in milliseconds: 200 for an ideograph or
/// kana, 70 for any other letter, 300 for a pausing mark that white space
/// follows or that ends the text, 150 for anything else but white space.
pub fn speech_estimate_ms(text: &str) -> u64 {
    let mut chars = text.chars().peekable();
    let mut sum = 0;
    while let Some(c) = chars.next() {
        sum += weight(c, chars.peek().copied());
    }
    sum
}

/// Markdown reduced to the text a voice reads: no code blocks, images,
/// bare addresses, rule lines or marks; link words kept; a list item ends
/// with a stop; one space between words and between paragraphs.
pub fn speech_text(markdown: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut fence: Option<&str> = None;
    for line in markdown.lines() {
        let t = line.trim();
        if let Some(open) = fence {
            if t.starts_with(open) {
                fence = None;
            }
            continue;
        }
        if let Some(open) = ["```", "~~~"].into_iter().find(|f| t.starts_with(f)) {
            fence = Some(open);
            continue;
        }
        if rule_line(t) {
            continue;
        }
        let (body, item) = unmarked(t);
        let mut said = inline(body);
        if item && !said.is_empty() && !said.ends_with(pausing) {
            said.push('.');
        }
        parts.push(said);
    }
    let joined = parts.join(" ");
    joined.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A table's rule line or a thematic break.
fn rule_line(t: &str) -> bool {
    let marks = t.chars().filter(|c| !c.is_whitespace());
    let mut any = false;
    for c in marks {
        if !matches!(c, '-' | '|' | ':' | '*' | '_' | '=') {
            return false;
        }
        any = true;
    }
    any && t
        .chars()
        .filter(|c| matches!(c, '-' | '*' | '_' | '='))
        .count()
        >= 3
}

/// The line without its heading, quote or list mark, and whether it was
/// a list item.
fn unmarked(t: &str) -> (&str, bool) {
    let t = t.trim_start_matches('>').trim_start();
    let heading = t.trim_start_matches('#');
    if heading.len() < t.len() && (heading.is_empty() || heading.starts_with(' ')) {
        return (heading.trim(), false);
    }
    for mark in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(mark) {
            return (rest.trim(), true);
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        let rest = &t[digits..];
        if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return (r.trim(), true);
        }
    }
    (t, false)
}

/// Inline marks taken out: images and bare addresses dropped, link and
/// code words kept, emphasis marks removed, table bars made spaces.
fn inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("![") {
            rest = skip_link(after).map_or(after, |(_, r)| r);
            continue;
        }
        if let Some(after) = rest.strip_prefix('[') {
            if let Some((words, r)) = skip_link(after) {
                out.push_str(words);
                rest = r;
                continue;
            }
        }
        if starts_address(rest) {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let addr = &rest[..end];
            // A sentence's stop after an address stays.
            let kept = addr.len() - addr.trim_end_matches(pausing).len();
            if kept > 0 {
                out.truncate(out.trim_end().len());
            }
            out.push_str(&addr[addr.len() - kept..]);
            rest = &rest[end..];
            continue;
        }
        match c {
            '`' | '*' | '~' => {}
            '|' => out.push(' '),
            '_' if !word_inside(&out, &rest[1..]) => {}
            _ => out.push(c),
        }
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// `words](address)` and what follows it.
fn skip_link(after: &str) -> Option<(&str, &str)> {
    let close = after.find("](")?;
    let tail = &after[close + 2..];
    let end = tail.find(')')?;
    Some((&after[..close], &tail[end + 1..]))
}

fn starts_address(s: &str) -> bool {
    ["http://", "https://", "www."]
        .iter()
        .any(|p| s.starts_with(p))
}

/// An underscore between two word characters, as in `snake_case`.
fn word_inside(before: &str, after: &str) -> bool {
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    word(before.chars().last()) && word(after.chars().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-KIT-16-1
    #[test]
    fn speech_estimate_uses_the_four_weights() {
        assert_eq!(speech_estimate_ms("Hi."), 440);
        assert_eq!(speech_estimate_ms("3.14"), 600);
        assert_eq!(speech_estimate_ms("漢字"), 400);
    }

    // T-KIT-16-2
    #[test]
    fn speech_text_drops_code_and_keeps_link_words() {
        let md = "See [the plan](https://example.com).\n\n```\nlet x = 1;\n```\n";
        assert_eq!(speech_text(md), "See the plan.");
    }

    #[test]
    fn marks_go_and_list_items_end_with_a_stop() {
        let md = "# Plan\n\n- **Beds** on the `south` fence\n- Soil!\n1. Water\n\n\
| a | b |\n|---|---|\n| 1 | 2 |\n\n![logo](x.png) Read https://example.com/a. snake_case _ok_";
        assert_eq!(
            speech_text(md),
            "Plan Beds on the south fence. Soil! Water. a b 1 2 Read. snake_case ok"
        );
    }
}
