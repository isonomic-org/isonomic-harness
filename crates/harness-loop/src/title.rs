// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The title a title step's reply gives, cleaned. A small model may answer
//! with its turn header, its thinking, a label, quotes or several lines;
//! none of that is a title. What is left is one line, or nothing, and
//! nothing falls back to the heuristic title.

use harness_core::Title;

/// The tags a thinking block opens and closes with.
const THINKING: &[(&str, &str)] = &[
    ("<think>", "</think>"),
    ("<thinking>", "</thinking>"),
    ("<reasoning>", "</reasoning>"),
];

/// Words a reply may start with that only name who is speaking, or label
/// what follows.
const HEADERS: &[&str] = &["assistant", "title"];

/// Marks that wrap a whole title: quotes and emphasis, as pairs.
const WRAPS: &[(&str, &str)] = &[
    ("**", "**"),
    ("__", "__"),
    ("\"", "\""),
    ("'", "'"),
    ("`", "`"),
    ("*", "*"),
    ("_", "_"),
    ("\u{201c}", "\u{201d}"),
    ("\u{2018}", "\u{2019}"),
];

/// The title in `reply`, or `None` when there is none to use: an empty
/// reply, a thinking block that never closes, or only headers and marks.
pub(crate) fn from_reply(reply: &str) -> Option<String> {
    let mut text = reply.to_owned();
    for (open, close) in THINKING {
        loop {
            let lower = text.to_ascii_lowercase();
            let Some(start) = lower.find(open) else {
                break;
            };
            // A block that never closes is all thinking: nothing to use.
            let end = lower[start..].find(close)? + start + close.len();
            text.replace_range(start..end, " ");
        }
        if text.to_ascii_lowercase().contains(close) {
            // A closing tag with no opening one: what came before it was
            // thinking, the rest is the answer.
            let lower = text.to_ascii_lowercase();
            let at = lower.rfind(close).unwrap_or(0) + close.len();
            text = text[at..].to_owned();
        }
    }
    let lines: Vec<String> = text
        .lines()
        .map(strip_marks)
        .map(|l| strip_header(&l))
        .filter(|l| !l.is_empty())
        .collect();
    // A first line that only leads into the next one ("Here is a title:")
    // is not the title.
    let line = match lines.as_slice() {
        [first, next, ..] if first.ends_with(':') => next.clone(),
        [first, ..] => first.clone(),
        [] => return None,
    };
    // "Sure! Here's a short title: Trip to Lisbon".
    let line = match line.to_ascii_lowercase().find("title:") {
        Some(at) if at > 0 => strip_marks(&line[at + "title:".len()..]),
        _ => line,
    };
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = Title::tidy(&line);
    (!title.is_empty()).then_some(title)
}

/// A line without special tokens (`<|im_start|>`), list and heading marks,
/// emphasis and quotes around it.
fn strip_marks(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find("<|") {
        out.push_str(&rest[..start]);
        match rest[start..].find("|>") {
            Some(end) => rest = &rest[start + end + 2..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    let mut line = out.trim();
    // Heading, list and quote marks, each with the space after it.
    loop {
        let before = line;
        for mark in ["#", "-", "*", ">"] {
            if let Some(after) = line.strip_prefix(mark) {
                let after = after.trim_start_matches(mark);
                if after.starts_with(' ') {
                    line = after.trim_start();
                }
            }
        }
        if line == before {
            break;
        }
    }
    // Quotes and emphasis only when they wrap the whole line.
    loop {
        let before = line;
        for (open, close) in WRAPS {
            if line.len() >= open.len() + close.len() {
                if let Some(inner) = line.strip_prefix(open).and_then(|l| l.strip_suffix(close)) {
                    line = inner.trim();
                }
            }
        }
        if line == before {
            break;
        }
    }
    line.to_owned()
}

/// A line without a leading speaker or label word (`assistant`,
/// `Title:`); a line that is only such a word is empty.
fn strip_header(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    for h in HEADERS {
        if let Some(after) = lower.strip_prefix(h) {
            let after = after.trim_start();
            if after.is_empty() {
                return String::new();
            }
            if let Some(rest) = after.strip_prefix(':') {
                let cut = line.len() - rest.len();
                return strip_marks(&line[cut..]);
            }
        }
    }
    line.to_owned()
}

#[cfg(test)]
mod tests {
    use super::from_reply;

    #[test]
    fn a_plain_reply_is_its_title() {
        assert_eq!(
            from_reply("Trip to Lisbon").as_deref(),
            Some("Trip to Lisbon")
        );
        assert_eq!(
            from_reply("  \"Trip to Lisbon\"\n").as_deref(),
            Some("Trip to Lisbon")
        );
    }

    #[test]
    fn headers_thinking_labels_and_marks_are_left_out() {
        let rows = [
            (
                "assistant\n<think>\nThinking Process:\n1. Analyze\n</think>\nLisbon in three days",
                "Lisbon in three days",
            ),
            (
                "<|im_start|>assistant\nThree days in Lisbon<|im_end|>",
                "Three days in Lisbon",
            ),
            ("Title: Three days in Lisbon", "Three days in Lisbon"),
            (
                "**Title:** \"Three days in Lisbon\"",
                "Three days in Lisbon",
            ),
            (
                "# Three days in Lisbon\nA plan for a short trip.",
                "Three days in Lisbon",
            ),
            ("<THINK>hmm</THINK>Lisbon plan", "Lisbon plan"),
            (
                "I should keep it short.</think>\nLisbon plan",
                "Lisbon plan",
            ),
            ("Assistant: Lisbon plan", "Lisbon plan"),
            ("Modelling a bridge", "Modelling a bridge"),
            ("İstanbul <think>x</think>in spring", "İstanbul in spring"),
            ("#1 priorities", "#1 priorities"),
            ("-5 degree nights", "-5 degree nights"),
            (">= vs > in Rust", ">= vs > in Rust"),
            ("*args and **kwargs", "*args and **kwargs"),
            ("__init__ explained", "__init__ explained"),
            ("`cargo` flags", "`cargo` flags"),
            ("C# tips", "C# tips"),
            ("Model trains for kids", "Model trains for kids"),
            ("Title insurance basics", "Title insurance basics"),
            ("Here is a title:\nTrip to Lisbon", "Trip to Lisbon"),
            (
                "Sure! Here's a short title: \"Trip to Lisbon\"",
                "Trip to Lisbon",
            ),
            ("- **Trip to Lisbon**", "Trip to Lisbon"),
            ("“Trip to Lisbon”", "Trip to Lisbon"),
            ("<think type=\"brief\">x</think>Lisbon", "Lisbon"),
            ("ǅemal's notes", "ǅemal's notes"),
        ];
        for (reply, want) in rows {
            assert_eq!(from_reply(reply).as_deref(), Some(want), "{reply:?}");
        }
    }

    #[test]
    fn a_reply_with_no_title_in_it_gives_none() {
        let rows = [
            "",
            "   \n\n",
            "assistant\n",
            "assistant\n<think>\nThinking Process:\n\n1.  **Analyze the Request:**\n    *   Task: Write a short title",
            "<think>only thinking</think>",
            "<|im_start|><|im_end|>",
            "\"\"",
        ];
        for reply in rows {
            assert_eq!(from_reply(reply), None, "{reply:?}");
        }
    }
}
