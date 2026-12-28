// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The title a title step's reply gives, cleaned. A small model may answer
//! with its turn header, its thinking, a label, quotes or several lines;
//! none of that is a title. What is left is one line, or nothing, and
//! nothing falls back to the heuristic title.

use crate::machine::{Phase, Session};
use crate::Output;
use harness_core::runtime::{TITLE_CHARS, TITLE_WAIT_MS};
use harness_core::*;

impl Session {
    /// Ends the title step's post-turn: the model's title, else the
    /// heuristic one, unless the person named the session meanwhile. Then
    /// the next message is claimed.
    pub(crate) fn finish_title(&mut self, model: Option<String>) {
        let since = |e: &&SessionEvent| !matches!(e.event, Event::TurnEnd(_));
        let mut after = self.events.iter().rev().take_while(since);
        let named = after.any(|e| matches!(e.event, Event::Title(_)));
        match model {
            _ if named => {}
            None => self.heuristic_title(),
            Some(title) => {
                let source = TitleSource::Model;
                self.emit(None, Event::Title(Title { title, source }));
            }
        }
        self.turn = None;
        self.claim();
    }

    /// A title step that takes too long is given up.
    pub(crate) fn title_late(&mut self) {
        let step = match self.turn.as_ref().map(|t| &t.phase) {
            Some(Phase::Model(s)) if s.purpose == Purpose::Title => s,
            _ => return,
        };
        if self.now.saturating_sub(step.started) < TITLE_WAIT_MS {
            return;
        }
        let (id, usage) = (step.id.clone(), step.reported);
        self.out.push(Output::CancelRequest(id.clone()));
        self.emit(
            Some(id.clone()),
            Event::Attempt(Attempt {
                outcome: AttemptOutcome::Cancelled,
                error: None,
                content: Vec::new(),
                usage,
                retry: 0,
                will_retry: false,
            }),
        );
        self.end_step(id, StepOutcome::Cancelled, usage);
        self.finish_title(None);
    }
}

/// `text` cut to at most [`TITLE_CHARS`] characters, at the end of a word
/// unless its first word is longer.
fn cut(text: &str) -> &str {
    let Some((end, next)) = text.char_indices().nth(TITLE_CHARS) else {
        return text;
    };
    let head = &text[..end];
    if next.is_whitespace() {
        return head.trim_end();
    }
    match head.rfind(char::is_whitespace) {
        Some(at) if at > 0 => head[..at].trim_end(),
        _ => head,
    }
}

/// The names of the tags a thinking block opens and closes with.
const THINKING: &[&str] = &["think", "thinking", "reasoning"];

/// Words a reply may start with that only name who is speaking, or label
/// what follows.
const HEADERS: &[&str] = &["assistant", "title"];

/// Marks that wrap a whole title: quotes and emphasis, as pairs.
/// Underscores are left, since they are part of names in code.
const WRAPS: &[(&str, &str)] = &[
    ("**", "**"),
    ("\"", "\""),
    ("'", "'"),
    ("`", "`"),
    ("*", "*"),
    ("\u{201c}", "\u{201d}"),
    ("\u{2018}", "\u{2019}"),
];

/// Where a `<name>` or `<name ...>` tag starts in `lower`, from `from`.
fn opening(lower: &str, name: &str, from: usize) -> Option<usize> {
    let tag = format!("<{name}");
    let mut at = from;
    while let Some(i) = lower[at..].find(&tag) {
        let start = at + i;
        let next = lower.as_bytes().get(start + tag.len()).copied();
        if matches!(next, Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'\n')) {
            return Some(start);
        }
        at = start + tag.len();
    }
    None
}

/// The title in `reply`, or `None` when there is none to use: an empty
/// reply, a thinking block that never closes, or only headers and marks.
pub(crate) fn from_reply(reply: &str) -> Option<String> {
    let mut text = reply.to_owned();
    for name in THINKING {
        let close = &format!("</{name}>");
        loop {
            let lower = text.to_ascii_lowercase();
            let Some(start) = opening(&lower, name, 0) else {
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
        .filter(|l| l.chars().any(char::is_alphanumeric))
        .collect();
    // A first line that only leads into the next one ("Here is a title:")
    // is not the title.
    let line = match lines.as_slice() {
        [first, next, ..] if first.ends_with(':') => next.clone(),
        [first, ..] => first.clone(),
        [] => return None,
    };
    // "Sure! Here's a short title: Trip to Lisbon", but not a title that
    // has the word in it ("HTML title: best practices").
    let lower = line.to_ascii_lowercase();
    let line = match lower.find("title:") {
        Some(at)
            if at > 0
                && (lower[..at]
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|w| w == "here" || w == "here's")
                    || !lower[..at].chars().any(|c| c.is_ascii_alphanumeric())) =>
        {
            strip_marks(&line[at + "title:".len()..])
        }
        _ => line,
    };
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if wordy(&line) {
        return None;
    }
    let title = Title::tidy(cut(&line));
    (!title.is_empty()).then_some(title)
}

/// A reply that reads as a sentence, not a title (rule MEM-21): more
/// than 12 words, or more than 40 characters in a script written without
/// spaces. The heuristic title is used instead.
fn wordy(line: &str) -> bool {
    let unspaced = line.chars().any(harness_log::search::unspaced);
    line.split_whitespace().count() > 12 || (unspaced && line.chars().count() > 40)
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
                let inner = line.strip_prefix(open).and_then(|l| l.strip_suffix(close));
                // Not two quoted parts: `"Dune" vs "Foundation"`.
                if let Some(inner) = inner.filter(|i| !i.contains(close)) {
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

    // T-MEM-21-1
    #[test]
    fn title_over_twelve_words_is_rejected() {
        let reply = "Sure! Here is a summary of what you asked about the database migration and the steps involved";
        assert_eq!(from_reply(reply), None);
        assert_eq!(from_reply(&"東".repeat(41)), None);
    }

    // T-MEM-21-2
    #[test]
    fn title_of_seven_words_is_kept() {
        let reply = "\"Plan the database migration for Friday night\"";
        assert_eq!(
            from_reply(reply).as_deref(),
            Some("Plan the database migration for Friday night")
        );
    }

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
            (
                "Setting the page title: a guide",
                "Setting the page title: a guide",
            ),
            ("HTML title: best practices", "HTML title: best practices"),
            (
                "Where to find the page title: tips",
                "Where to find the page title: tips",
            ),
            ("\"Dune\" vs \"Foundation\"", "\"Dune\" vs \"Foundation\""),
            ("*foo* and *bar*", "*foo* and *bar*"),
            ("__init__", "__init__"),
            ("---\nTrip to Lisbon", "Trip to Lisbon"),
            ("<thinker> club notes", "<thinker> club notes"),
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
