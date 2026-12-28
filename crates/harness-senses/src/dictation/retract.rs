// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! "Scratch that" takes back the sentence before it (rule 7.22). No other
//! words are a cue by rule: other corrections are the model's, under the
//! guard.

use super::Rules;

/// The cues, by language.
const CUES: &[(&str, &[&str])] = &[
    ("en", &["scratch that", "delete that"]),
    ("es", &["borra eso"]),
    ("de", &["streich das"]),
    ("fr", &["efface ça"]),
];

const SENTENCE: &[char] = &['.', '!', '?', '…', '。', '！', '？'];

/// "Scratch that" removes the sentence before it (rule 7.22): a cue that
/// stands between the start, a sentence mark, a comma or a line feed and
/// the end or a sentence mark takes itself, its marks and the sentence
/// before it (back to the previous sentence mark or line feed) away.
pub fn retract(text: &str, rules: &Rules<'_>) -> String {
    let Some(language) = rules.language() else {
        return text.to_owned();
    };
    let Some((_, cues)) = CUES.iter().find(|(l, _)| *l == language) else {
        return text.to_owned();
    };
    let mut text = text.to_owned();
    while let Some((start, end)) = cues.iter().find_map(|c| find(&text, c)) {
        let before = text[..start].trim_end();
        let before = before.strip_suffix(',').unwrap_or(before).trim_end();
        let body = before.trim_end_matches(SENTENCE);
        let keep = body.rfind(|c: char| SENTENCE.contains(&c) || c == '\n');
        let keep = keep.map_or(0, |i| {
            i + body[i..].chars().next().map_or(1, char::len_utf8)
        });
        let rest = text[end..].trim_start();
        let head = text[..keep].to_owned();
        text = match (head.trim_end().is_empty(), rest.is_empty()) {
            (true, _) => rest.to_owned(),
            (false, true) => head.trim_end().to_owned(),
            (false, false) if head.ends_with('\n') => format!("{head}{rest}"),
            (false, false) => format!("{} {rest}", head.trim_end()),
        };
    }
    text
}

/// Where a cue that counts stands: from its first letter to the end of
/// the marks after it.
fn find(text: &str, cue: &str) -> Option<(usize, usize)> {
    let lower = text.to_lowercase();
    // Lower-casing keeps byte offsets only for text whose case changes do
    // not change lengths; otherwise no cue is looked for.
    if lower.len() != text.len() {
        return None;
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find(cue) {
        let start = from + at;
        let end = start + cue.len();
        from = start + 1;
        let lead = text[..start].trim_end_matches([' ', '\t']);
        let opens = lead.is_empty()
            || lead.ends_with(|c: char| SENTENCE.contains(&c) || c == ',' || c == '\n');
        let joined = text[..start]
            .chars()
            .last()
            .is_some_and(char::is_alphanumeric);
        let after = &text[end..];
        let marks = after.len()
            - after
                .trim_start_matches(|c: char| SENTENCE.contains(&c) || c == ',')
                .len();
        let tail = &after[marks..];
        let closes = tail.trim().is_empty() || after[..marks].contains(SENTENCE);
        let word_goes_on = after.chars().next().is_some_and(char::is_alphanumeric);
        if opens && closes && !joined && !word_goes_on {
            return Some((start, end + marks));
        }
    }
    None
}

#[cfg(test)]
#[path = "retract_tests.rs"]
mod tests;
