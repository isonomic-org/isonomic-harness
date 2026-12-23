// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! From what a speech recogniser returned to a transcript: clean the text,
//! drop what was never said, write the person's own words as they write
//! them, and number what is left. Pure and deterministic.

mod common;
mod vocabulary;

pub use common::COMMON;
pub use vocabulary::Term;

use crate::words::{fold, is_number, parts};
use vocabulary::Vocabulary;

/// Where sound was captured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// The microphone: the person.
    Mic,
    /// The computer's own sound: the others in a call.
    System,
}

impl From<Source> for harness_core::capture::CaptureSource {
    fn from(source: Source) -> Self {
        match source {
            Source::Mic => Self::Mic,
            Source::System => Self::System,
        }
    }
}

/// One finished stretch of speech, as the recogniser returned it. Times
/// count from the start of the capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeardSegment {
    /// Where it was heard.
    pub source: Source,
    /// When it began.
    pub start_ms: u64,
    /// When it ended.
    pub end_ms: u64,
    /// The recogniser's text.
    pub text: String,
    /// The language it was heard in, as a language tag.
    pub language: Option<String>,
}

/// One numbered segment of a transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    /// Its number in the capture, from 1.
    pub n: u32,
    /// Where it was heard.
    pub source: Source,
    /// When it began; never before the end of the source's last segment.
    pub start_ms: u64,
    /// When it ended.
    pub end_ms: u64,
    /// The text: one line, single spaces, the person's words applied.
    pub text: String,
    /// The same text before the person's words were applied: what the
    /// recogniser first said.
    pub said: String,
    /// The language it was heard in, as a language tag.
    pub language: Option<String>,
}

/// How many segments were dropped or cut short, by reason.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dropped {
    /// No letter or digit in it.
    pub empty: u32,
    /// Only a phrase of [`STOCK`], and short.
    pub stock: u32,
    /// The same text as the one before.
    pub repeat: u32,
    /// Kept, but cut at [`MAX_CHARS`].
    pub cut: u32,
}

/// The longest text a segment keeps, in characters. A recogniser stuck in
/// a loop returns more.
pub const MAX_CHARS: usize = 2_000;

/// A stock phrase is dropped only from a segment shorter than this.
pub const STOCK_BELOW_MS: u64 = 1_500;

/// The same text again within this long after the last is a repeat.
pub const REPEAT_WITHIN_MS: u64 = 2_000;

/// What recognisers write for silence, noise or music. Compared without
/// case or marks, except that a phrase in brackets needs its brackets:
/// "Music" is a word a person may say.
pub const STOCK: &[&str] = &[
    "Thank you.",
    "Thank you very much.",
    "Thank you for watching.",
    "Thank you for listening.",
    "Thank you so much for watching.",
    "Thanks for watching.",
    "Thanks for listening.",
    "Please subscribe.",
    "Please subscribe to my channel.",
    "Like and subscribe.",
    "See you next time.",
    "See you in the next video.",
    "You",
    "[Music]",
    "[Applause]",
    "[Laughter]",
    "[Silence]",
    "[Noise]",
    "[Background noise]",
    "[Blank audio]",
    "[Inaudible]",
    "[No speech]",
    "Gracias por ver el video.",
    "Merci d'avoir regardé cette vidéo.",
    "Vielen Dank fürs Zuschauen.",
];

/// Turns a capture's heard segments into its transcript. One per capture.
#[derive(Clone, Debug, Default)]
pub struct Assembler {
    vocabulary: Vocabulary,
    count: u32,
    dropped: Dropped,
    /// Per source: the end of the last segment heard, its words, and where
    /// the last kept one ended.
    last: [Option<Last>; 2],
}

#[derive(Clone, Debug)]
struct Last {
    words: String,
    heard_end_ms: u64,
    kept_end_ms: u64,
}

impl Assembler {
    /// An assembler for one capture, with the person's own words.
    pub fn new(vocabulary: Vec<Term>) -> Self {
        Assembler {
            vocabulary: Vocabulary::new(vocabulary),
            ..Assembler::default()
        }
    }

    /// Take the next segment heard. `None`: dropped, and counted.
    pub fn take(&mut self, heard: HeardSegment) -> Option<Segment> {
        let whole = clean(&heard.text);
        let said = cut(&whole);
        if !said.chars().any(char::is_alphanumeric) {
            self.dropped.empty += 1;
            return None;
        }
        let length = heard.end_ms.saturating_sub(heard.start_ms);
        if length < STOCK_BELOW_MS && is_stock(&said) {
            self.dropped.stock += 1;
            return None;
        }
        let words = plain(&said);
        let last = &mut self.last[heard.source as usize];
        if let Some(last) = last {
            let soon = heard.start_ms.saturating_sub(last.heard_end_ms) <= REPEAT_WITHIN_MS;
            if soon && last.words == words && !may_repeat(&words) {
                last.heard_end_ms = last.heard_end_ms.max(heard.end_ms);
                self.dropped.repeat += 1;
                return None;
            }
        }
        let floor = last.as_ref().map_or(0, |l| l.kept_end_ms);
        let start_ms = heard.start_ms.max(floor);
        let end_ms = heard.end_ms.max(start_ms);
        *last = Some(Last {
            words,
            heard_end_ms: heard.end_ms,
            kept_end_ms: end_ms,
        });
        self.count += 1;
        self.dropped.cut += u32::from(said.len() < whole.len());
        Some(Segment {
            n: self.count,
            source: heard.source,
            start_ms,
            end_ms,
            text: self.vocabulary.apply(&said, heard.language.as_deref()),
            said,
            language: heard.language,
        })
    }

    /// What was dropped so far.
    pub fn dropped(&self) -> Dropped {
        self.dropped
    }
}

/// One line without control characters, ends trimmed, spaces folded.
fn clean(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter(|c| c.is_whitespace() || !c.is_control())
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// At most [`MAX_CHARS`], cut between words where there is a space: half a
/// number is a wrong number.
fn cut(text: &str) -> String {
    let Some((end, next)) = text.char_indices().nth(MAX_CHARS) else {
        return text.to_owned();
    };
    let head = &text[..end];
    let whole = if next == ' ' {
        head
    } else {
        head.rsplit_once(' ').map_or(head, |(before, _)| before)
    };
    whole.trim_end().to_owned()
}

/// The words alone, folded, for comparing two texts.
fn plain(text: &str) -> String {
    let words: Vec<String> = text
        .split(' ')
        .map(|t| fold(parts(t).core))
        .filter(|w| !w.is_empty())
        .collect();
    words.join(" ")
}

fn is_stock(text: &str) -> bool {
    let words = plain(text);
    let bracketed = |t: &str| t.starts_with(['[', '(', '*', '♪']);
    STOCK
        .iter()
        .any(|s| plain(s) == words && (!bracketed(s) || bracketed(text)))
}

/// Said twice on purpose: digits read out one at a time, and commands.
fn may_repeat(words: &str) -> bool {
    crate::dictate::is_command(words) || words.split(' ').all(is_number)
}
