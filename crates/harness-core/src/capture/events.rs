// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The payloads of the capture events. None carries `turn` or `step`, and
//! none is model history.

use super::*;
use crate::approval::Decider;
use crate::error::ErrorInfo;
use serde::{Deserialize, Serialize};

/// `capture.start`: a person started a capture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptureStart {
    /// The capture; its other events name it.
    pub capture: CaptureId,
    /// What it is for.
    pub kind: CaptureKind,
    /// What it records.
    pub sources: Vec<CaptureSource>,
    /// The speech model's role: `accurate`, `fast` or `wide`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The language spoken, as a language tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// A meeting's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Who started it.
    pub by: Decider,
    /// No role was quick enough; this one is the least slow (revision 14).
    #[serde(default, skip_serializing_if = "is_false")]
    pub slow: bool,
    /// What the computer's sound covers: an app's identifier, or `all`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_scope: Option<String>,
    /// How the computer's sound is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_path: Option<SystemPath>,
    /// An app's sound was asked and could not be had; it is all sound.
    #[serde(default, skip_serializing_if = "is_false")]
    pub scope_fallback: bool,
    /// How the microphone was opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mic_mode: Option<MicMode>,
    /// The input device's name; never its identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// The device asked for was missing; the system's default is used.
    #[serde(default, skip_serializing_if = "is_false")]
    pub device_fallback: bool,
    /// `mix`, or the number of the one input channel used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// The person's words were more than a capture takes, and were cut.
    #[serde(default, skip_serializing_if = "is_false")]
    pub vocabulary_cut: bool,
}

impl CaptureStart {
    /// Whether it holds something of revision 14.
    pub(crate) fn is_later(&self) -> bool {
        self.slow
            || self.system_scope.is_some()
            || self.system_path.is_some()
            || self.scope_fallback
            || self.mic_mode.is_some()
            || self.device.is_some()
            || self.device_fallback
            || self.channel.is_some()
            || self.vocabulary_cut
    }
}

/// `transcript`: one finished stretch of speech, as text. Times count from
/// the capture's start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    /// The capture.
    pub capture: CaptureId,
    /// Its number in the capture: 1, 2, 3, … with no gaps, in log order.
    /// With two sources, times may go back from one number to the next.
    pub n: u32,
    /// Where it was heard.
    pub source: CaptureSource,
    /// When it began.
    pub start_ms: u64,
    /// When it ended.
    pub end_ms: u64,
    /// The text, with the person's own words written as they write them.
    pub text: String,
    /// What the recogniser first wrote, where `text` differs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    /// The language it was heard in, as a language tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// It was cut at the longest a segment may be, and goes on in the
    /// source's next one (revision 14).
    #[serde(default, skip_serializing_if = "is_false")]
    pub forced: bool,
    /// A remote speaker's number. Reserved: always absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<u32>,
}

/// `capture.gap`: a stretch of a capture with no text, and why (revision
/// 14). Times count from the capture's start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureGap {
    /// The capture.
    pub capture: CaptureId,
    /// The source; absent when every source was affected (paused, slept).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<CaptureSource>,
    /// Where it starts.
    pub at_ms: u64,
    /// How long it is.
    pub ms: u64,
    /// Why.
    pub reason: GapReason,
}

/// How many segments a capture heard and did not keep, by reason.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DroppedSegments {
    /// Nothing said.
    #[serde(skip_serializing_if = "none")]
    pub empty: u32,
    /// Only what a recogniser writes for silence.
    #[serde(skip_serializing_if = "none")]
    pub stock: u32,
    /// The same as the one before.
    #[serde(skip_serializing_if = "none")]
    pub repeat: u32,
    /// A recogniser stuck in a loop (revision 14).
    #[serde(skip_serializing_if = "none")]
    pub looped: u32,
    /// The microphone hearing the speakers (revision 14).
    #[serde(skip_serializing_if = "none")]
    pub echo: u32,
    /// Under 250 ms of speech, dropped before recognition (revision 14).
    #[serde(skip_serializing_if = "none")]
    pub short: u32,
}

impl DroppedSegments {
    /// Whether it counts something of revision 14.
    pub(crate) fn is_later(&self) -> bool {
        self.looped + self.echo + self.short > 0
    }
}

/// A change of the microphone's mode during a capture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MicModeAt {
    /// When, from the capture's start.
    pub at_ms: u64,
    /// The new mode.
    pub mode: MicMode,
}

/// A language's share of the speech a capture kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageShare {
    /// The tag.
    pub language: String,
    /// Whole percent of `speech_ms`.
    pub percent: u8,
}

fn none(n: &u32) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// `capture.end`: listening is over. Exactly one per `capture.start`; it
/// is written when the session is next read if the engine stopped first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptureEnd {
    /// The capture.
    pub capture: CaptureId,
    /// Why.
    pub reason: CaptureStop,
    /// How long it ran. When the engine stopped first: the greatest
    /// `end_ms` of its segments.
    pub duration_ms: u64,
    /// The lengths of its `transcript` events added up, over all sources:
    /// more than `duration_ms` when two sources spoke at once.
    pub speech_ms: u64,
    /// How many `transcript` events it has.
    pub segments: u32,
    /// How much sound was dropped before it could be transcribed, added
    /// up over all sources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost_ms: Option<u64>,
    /// What was heard and not kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped: Option<DroppedSegments>,
    /// How many segments were kept, but were too long and cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<u32>,
    /// What broke.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorInfo>,
    /// A screen watch's glances (revision 13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glances: Option<u32>,
    /// A screen watch's pauses, added up (revision 13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_ms: Option<u64>,
    /// Every stretch without text that is not lost sound: paused, slept,
    /// silent, rebuilt (revision 14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_ms: Option<u64>,
    /// Words replaced by one of the person's words (revision 14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrected: Option<u32>,
    /// The first 16 changes of the microphone's mode (revision 14).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mic_modes: Vec<MicModeAt>,
    /// There were more than 16.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mic_modes_more: bool,
    /// Up to five languages heard, largest share first (revision 14).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<LanguageShare>,
}

impl CaptureEnd {
    /// The end of a capture with nothing in it but these.
    pub fn new(capture: CaptureId, reason: CaptureStop, duration_ms: u64) -> Self {
        CaptureEnd {
            capture,
            reason,
            duration_ms,
            speech_ms: 0,
            segments: 0,
            lost_ms: None,
            dropped: None,
            cut: None,
            error: None,
            glances: None,
            paused_ms: None,
            gap_ms: None,
            corrected: None,
            mic_modes: Vec::new(),
            mic_modes_more: false,
            languages: Vec::new(),
        }
    }

    /// Whether it holds something of revision 14.
    pub(crate) fn is_later(&self) -> bool {
        self.gap_ms.is_some()
            || self.corrected.is_some()
            || !self.mic_modes.is_empty()
            || !self.languages.is_empty()
            || self.dropped.is_some_and(|d| d.is_later())
    }
}

/// `capture.delivered`: where a dictation's text went. One for each
/// dictation that ended `stopped` or `limit`, also when nothing was typed;
/// written when the session is next read if the engine stopped first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptureDelivered {
    /// The capture.
    pub capture: CaptureId,
    /// The app in front when the person stopped, where it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<AppRef>,
    /// How the text was put there; only when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<InsertMethod>,
    /// How many characters were put there, where that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chars: Option<u64>,
    /// What became of it.
    pub outcome: DeliveryOutcome,
    /// How it was cleaned up; absent when there was no text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polish: Option<Polish>,
    /// The text, cleaned up, for the person to copy; absent when there was
    /// none, or when it is withheld from the log.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Why it was not put there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorInfo>,
}
