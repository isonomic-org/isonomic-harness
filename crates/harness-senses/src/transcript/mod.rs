// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! From what a speech recogniser returned to a transcript: clean the text,
//! drop what was never said or what the microphone heard of the speakers,
//! write the person's own words as they write them, and number what is
//! left. Pure and deterministic. [`render`] writes a transcript back out.

mod common;
mod echo;
mod language;
mod loops;
pub mod render;
mod stock;
mod vocabulary;

pub(crate) use common::is_common;
pub use common::COMMON;
pub use echo::similarity;
pub use loops::collapse;
pub use stock::{STOCK_ALWAYS, STOCK_SHORT};
pub(crate) use vocabulary::distance;
pub use vocabulary::Term;

use crate::words::{fold, is_number, parts};
use echo::Signal;
use harness_core::capture::{CaptureKind, CaptureSource, LanguageShare};
use language::Languages;
use std::collections::VecDeque;
use vocabulary::Vocabulary;

/// Where sound was captured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// The microphone: the person.
    #[default]
    Mic,
    /// The computer's own sound: the others in a call.
    System,
}

impl From<Source> for CaptureSource {
    fn from(source: Source) -> Self {
        match source {
            Source::Mic => Self::Mic,
            Source::System => Self::System,
        }
    }
}

/// One finished stretch of speech, as the recogniser returned it. Times
/// count from the start of the capture. No field can hold sound.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
    /// Detected speech inside it; 0 when not known.
    pub speech_ms: u32,
    /// The share, 0 to 100, of a microphone segment's sound that the
    /// computer's sound does not explain; `None` when that was silent or
    /// absent.
    pub local: Option<u8>,
    /// Cut at the longest a segment may be; it goes on in the next one.
    pub forced: bool,
    /// Its length and the time recognition took, for the speed gate.
    pub audio_ms: u32,
    /// See `audio_ms`.
    pub work_ms: u32,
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
    /// Cut at the longest a segment may be.
    pub forced: bool,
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
    /// A recogniser stuck in a loop.
    pub looped: u32,
    /// The microphone hearing the speakers.
    pub echo: u32,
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
    corrected: u32,
    /// Per source: the end of the last segment heard, its words, and where
    /// the last kept one ended.
    last: [Option<Last>; 2],
    /// A meeting that hears both sources: microphone segments the signal
    /// cannot decide wait for the computer's sound around them.
    echo: bool,
    /// A meeting: apps' sound plays, so caption artefacts and phrases with
    /// too little speech are dropped (a dictation keeps what is said).
    meeting: bool,
    held: VecDeque<HeardSegment>,
    /// Kept segments of the computer's sound: start, end, text.
    heard: Vec<(u64, u64, String)>,
    languages: Languages,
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

    /// An assembler for a capture of `kind` over `sources`: a meeting that
    /// hears both drops the microphone's echo of the speakers. A dictation
    /// and a spoken message leave the person's terms to their finish, which
    /// applies them to the joined text.
    pub fn for_kind(kind: &CaptureKind, sources: &[CaptureSource], vocabulary: Vec<Term>) -> Self {
        let speech = matches!(kind, CaptureKind::Dictation | CaptureKind::VoiceInput);
        let vocabulary = if speech { Vec::new() } else { vocabulary };
        let both =
            sources.contains(&CaptureSource::Mic) && sources.contains(&CaptureSource::System);
        let meeting = *kind == CaptureKind::Meeting;
        Assembler {
            echo: meeting && both,
            meeting,
            ..Assembler::new(vocabulary)
        }
    }

    /// Take the next segment heard. `None`: dropped and counted, or held
    /// until [`release`](Self::release) can decide it.
    pub fn take(&mut self, heard: HeardSegment) -> Option<Segment> {
        let heard = self.prepare(heard)?;
        if self.echo && heard.source == Source::Mic {
            let unsure =
                echo::signal(heard.local) == Signal::Unsure && echo::word_count(&heard.text) >= 3;
            if echo::signal(heard.local) == Signal::Echo {
                self.dropped.echo += 1;
                return None;
            }
            if unsure || !self.held.is_empty() {
                self.held.push_back(heard);
                return None;
            }
        }
        let system = heard.source == Source::System;
        let kept = self.decide(heard);
        if let (true, Some(k)) = (system, &kept) {
            self.heard.push((k.start_ms, k.end_ms, k.said.clone()));
        }
        kept
    }

    /// Held microphone segments that can now be decided, in order: the
    /// computer's sound reached past them, or `capture_ms` is 2.5 s past
    /// their end.
    pub fn release(&mut self, capture_ms: u64) -> Vec<Segment> {
        let reached = self.heard.last().map_or(0, |h| h.1);
        let due = |h: &HeardSegment| {
            let until = h.end_ms + echo::WINDOW_MS;
            reached >= until || capture_ms >= until
        };
        self.drain(due)
    }

    /// The capture ended: decide everything held.
    pub fn finish(&mut self) -> Vec<Segment> {
        self.drain(|_| true)
    }

    fn drain(&mut self, due: impl Fn(&HeardSegment) -> bool) -> Vec<Segment> {
        let mut out = Vec::new();
        while self.held.front().is_some_and(&due) {
            let h = self.held.pop_front().expect("a held segment");
            if echo::signal(h.local) != Signal::Own
                && echo::word_count(&h.text) >= 3
                && self.echoes(&h)
            {
                self.dropped.echo += 1;
                continue;
            }
            out.extend(self.decide(h));
        }
        out
    }

    /// The text rule: the computer said the same around it.
    fn echoes(&self, mic: &HeardSegment) -> bool {
        let (from, to) = (
            mic.start_ms.saturating_sub(echo::WINDOW_MS),
            mic.end_ms + echo::WINDOW_MS,
        );
        let near = self.heard.iter().filter(|h| h.1 >= from && h.0 <= to);
        let joined = near.map(|h| h.2.as_str()).collect::<Vec<_>>().join(" ");
        similarity(&mic.text, &joined) >= echo::SIMILAR
    }

    /// The rules on the text alone; the text is cleaned in place.
    fn prepare(&mut self, mut heard: HeardSegment) -> Option<HeardSegment> {
        let whole = clean(&heard.text);
        let total = whole.split(' ').filter(|w| !w.is_empty()).count();
        let (collapsed, removed) = collapse(&whole);
        if total > 0 && removed * 100 > total * 70 {
            self.dropped.looped += 1;
            return None;
        }
        let said = cut(&collapsed);
        if !said.chars().any(char::is_alphanumeric) {
            self.dropped.empty += 1;
            return None;
        }
        let length = heard.end_ms.saturating_sub(heard.start_ms);
        let near_silence = (1..stock::SHORT_SPEECH_MS).contains(&heard.speech_ms);
        let heard_on_air = self.meeting
            && (stock::always(&said)
                || stock::short(&said, heard.speech_ms)
                || (near_silence && self.vocabulary.covers(&said)));
        let stock = heard_on_air || (length < STOCK_BELOW_MS && is_stock(&said));
        if stock {
            self.dropped.stock += 1;
            return None;
        }
        self.dropped.cut += u32::from(said.len() < collapsed.len());
        heard.text = said;
        Some(heard)
    }

    /// Repeats, times, the language, the person's words and the number.
    fn decide(&mut self, heard: HeardSegment) -> Option<Segment> {
        let said = heard.text;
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
        let language = self
            .languages
            .decide(heard.source, heard.language, heard.audio_ms);
        self.languages
            .count(heard.source, language.as_deref(), end_ms - start_ms);
        let (text, replaced) = self.vocabulary.apply(&said, language.as_deref());
        self.corrected += replaced;
        Some(Segment {
            n: self.count,
            source: heard.source,
            start_ms,
            end_ms,
            text,
            said,
            language,
            forced: heard.forced,
        })
    }

    /// What was dropped so far.
    pub fn dropped(&self) -> Dropped {
        self.dropped
    }

    /// Words replaced by one of the person's words so far.
    pub fn corrected(&self) -> u32 {
        self.corrected
    }

    /// Up to five languages heard, with their share of the kept speech.
    pub fn languages(&self) -> Vec<LanguageShare> {
        self.languages.shares()
    }
}

/// One line without control characters or characters that do not show
/// (a zero-width or tag character hides nothing in a transcript), ends
/// trimmed, spaces folded. What was heard is outside content: requests
/// frame it, and the hidden characters go first, so none split inside a
/// frame mark rejoins it. A live final and a file's paragraph are both
/// cleaned with it.
pub fn clean(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter(|c| c.is_whitespace() || (!c.is_control() && harness_core::text::shows(*c)))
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
    crate::dictation::is_command(words) || words.split(' ').all(is_number)
}
