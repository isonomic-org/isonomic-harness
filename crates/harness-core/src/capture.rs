// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Captures: a recording of the screen or of sound that a person starts,
//! and the four events that record one (schema part `capture.v1.json`,
//! revision 3).
//!
//! A capture's events carry no `turn` and no `step`, may stand anywhere
//! after `session.start`, and are never part of what a model reads. Sound
//! and pictures are never recorded, only text.

use crate::approval::Decider;
use crate::error::ErrorInfo;
use serde::{Deserialize, Serialize};

pub use crate::ids::CaptureId;

open_enum!(
    /// What a capture is for.
    CaptureKind {
        /// Speech typed out as text where the person is typing.
        Dictation,
        /// Speech sent to the assistant as a message.
        VoiceInput,
        /// A meeting, recorded for notes.
        Meeting,
        /// The screen, watched while the person allows it.
        ScreenWatch,
    }
);

open_enum!(
    /// What a capture records.
    CaptureSource {
        /// The microphone.
        Mic,
        /// The sound the device plays.
        System,
        /// The screen.
        Screen,
    }
);

open_enum!(
    /// How text was put where the person is typing.
    InsertMethod {
        /// Set in the field itself.
        Element,
        /// Pasted, with the clipboard given back afterwards.
        Paste,
        /// Typed key by key.
        Keys,
    }
);

open_enum!(
    /// Why a capture ended.
    CaptureStop {
        /// The person stopped it.
        Stopped,
        /// The person threw it away: nothing is done with it. Segments
        /// already in the log stay there.
        Cancelled,
        /// It reached its longest time.
        Limit,
        /// The person withdrew a permission it needs.
        Revoked,
        /// It broke, or the engine stopped while it ran.
        Failed,
    }
);

open_enum!(
    /// What became of a dictation's text.
    DeliveryOutcome {
        /// It was put where the person was typing.
        Ok,
        /// There was no text to put anywhere.
        Empty,
        /// It was not put there, on purpose: a password field, another app
        /// in front, a permission withdrawn.
        Refused,
        /// It could not be put there; none of it is there.
        Failed,
        /// All or part of it may be there: typing broke off, or the engine
        /// stopped meanwhile. Not to be tried again without asking.
        Unknown,
    }
);

open_enum!(
    /// How a dictation's text was cleaned up.
    Polish {
        /// By fixed rules.
        Rules,
        /// By a model.
        Model,
        /// By fixed rules, because the model's text was not used.
        RulesFallback,
    }
);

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
}

fn none(n: &u32) -> bool {
    *n == 0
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
}

/// An app on the person's computer.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AppRef {
    /// Its identifier on the operating system.
    pub id: String,
    /// Its name, for the person.
    pub name: String,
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
