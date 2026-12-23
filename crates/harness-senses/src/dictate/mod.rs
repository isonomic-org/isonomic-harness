// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! From what was dictated to the text that is typed, by rules alone: no
//! model, the same result every time, on every machine.
//!
//! [`join`] puts a dictation's segments together, one per line, and
//! [`polish`] cleans that text. Keep the joined text to undo the clean-up;
//! [`join_said`] is what to show the person as "what you said".

mod lists;
mod rules;

pub use lists::{FILLERS, REAL_REPEATS};
pub(crate) use rules::is_command;

use crate::transcript::Segment;
use crate::words::primary;

/// How text is written, by the kind of app it goes to. The caller picks
/// it from the app in front.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Style {
    /// Whole sentences: every rule. For any app not named below.
    #[default]
    Sentences,
    /// Messages: as `Sentences`, without a full stop added to a single
    /// sentence.
    Chat,
    /// Code editors and terminals: only fillers are removed, and the text
    /// is always one line, so nothing in it can run a command.
    Literal,
}

/// A dictation's segments as one text, one segment to a line. This is what
/// [`polish`] reads: it needs to know where a segment ends.
pub fn join(segments: &[Segment]) -> String {
    let texts: Vec<&str> = segments.iter().map(|s| s.text.as_str()).collect();
    texts.join("\n")
}

/// What the recogniser first said, one segment to a line: to show the
/// person, not to type.
pub fn join_said(segments: &[Segment]) -> String {
    let texts: Vec<&str> = segments.iter().map(|s| s.said.as_str()).collect();
    texts.join("\n")
}

/// Clean up dictated `text`, one segment to a line (see [`join`]).
/// `language` is a language tag; the rules that need a word list run for
/// English, Spanish, French and German and are skipped for the rest.
///
/// In this order: a segment that is only "new line" or "new paragraph"
/// becomes a break; fillers go, with their commas; "scratch that" or
/// "no wait" at the start of a clause removes the clause before it; a word
/// said twice is kept once; sentences and the English "I" get capitals;
/// the text gets a final mark and one space after it. No rule but the
/// taking back of a clause removes a number.
pub fn polish(text: &str, style: Style, language: &str) -> String {
    let language = primary(language);
    let cleaned = match style {
        Style::Literal => rules::literal(text, &language),
        Style::Sentences | Style::Chat => rules::sentences(text, style, &language),
    };
    deliverable(&cleaned, style)
}

fn breaks(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// A line break or control character: what an app that runs commands could
/// take for the end of one. Never typed into a [`Style::Literal`] app.
pub fn ends_line(c: char) -> bool {
    breaks(c) || c.is_control()
}

/// `text` as it may be typed into an app, whoever wrote it. `Literal`: one
/// line, every line break and control character a space. Otherwise line
/// feeds stay, a tab becomes a space (it would move to the next field),
/// and other control characters go. Characters that hide or reorder text
/// go in every style.
pub fn deliverable(text: &str, style: Style) -> String {
    let text = text.replace("\r\n", "\n");
    let hidden = |c: char| matches!(c, '\u{200b}' | '\u{2060}' | '\u{feff}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    text.chars()
        .filter(|c| !hidden(*c))
        .filter_map(|c| match style {
            Style::Literal if ends_line(c) => Some(' '),
            _ if breaks(c) => Some('\n'),
            _ if c == '\t' => Some(' '),
            _ => (!c.is_control()).then_some(c),
        })
        .collect()
}
