// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a capture shares beside its listener: the mark the person sees
//! while it runs, its time limits, how gaps become `capture.gap` events,
//! and what happens to its text once it ended (a [`Finisher`]).

mod finish;
mod gaps;
mod memory;

pub use finish::{CaptureTurn, Finish, Finished, Finisher, TranscriptFinisher, CAPTURE_TEXT_MAX};
pub use gaps::GapMerger;
pub use memory::{MemoryIndicator, Shown};

use crate::SenseResult;
use harness_core::capture::{CaptureKind, CaptureSource};
use harness_core::future::BoxFuture;
use harness_core::{CaptureId, SessionId};

/// What the mark says. The engine supplies the words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndicatorKey {
    /// The microphone listens.
    Listening,
    /// The computer's sound is transcribed.
    TranscribingSound,
    /// Both: a call.
    TranscribingCall,
    /// Paused by the person.
    Paused,
    /// The screen is watched.
    Watching,
}

impl IndicatorKey {
    /// `listening`, `transcribing_sound`, `transcribing_call`, `paused`,
    /// `watching`.
    pub fn as_str(self) -> &'static str {
        match self {
            IndicatorKey::Listening => "listening",
            IndicatorKey::TranscribingSound => "transcribing_sound",
            IndicatorKey::TranscribingCall => "transcribing_call",
            IndicatorKey::Paused => "paused",
            IndicatorKey::Watching => "watching",
        }
    }
}

/// The mark for a capture of `sources` (rule AUD-25.1).
pub fn indicator_key(sources: &[CaptureSource], paused: bool) -> IndicatorKey {
    let has = |s: CaptureSource| sources.contains(&s);
    match (paused, has(CaptureSource::Mic), has(CaptureSource::System)) {
        (true, ..) => IndicatorKey::Paused,
        (_, true, true) => IndicatorKey::TranscribingCall,
        (_, false, true) => IndicatorKey::TranscribingSound,
        _ if has(CaptureSource::Screen) => IndicatorKey::Watching,
        _ => IndicatorKey::Listening,
    }
}

/// The mark a person sees while a capture runs, above every window. The
/// engine implements it over its helper. No setting, tool or model output
/// reaches it.
pub trait Indicator: Send + Sync {
    /// Show or change the mark. An error means it is not visible: the
    /// capture does not start, or ends.
    fn set<'a>(
        &'a self,
        session: &'a SessionId,
        capture: &'a CaptureId,
        key: IndicatorKey,
    ) -> BoxFuture<'a, SenseResult<()>>;

    /// Take it away.
    fn clear<'a>(&'a self, session: &'a SessionId, capture: &'a CaptureId) -> BoxFuture<'a, ()>;
}

/// The time limits of one capture, in milliseconds (rule AUD-01.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The longest it runs.
    pub max_ms: u64,
    /// The longest it hears no speech, paused and slept time left out.
    pub silence_ms: Option<u64>,
    /// The longest it stays paused.
    pub pause_max_ms: u64,
    /// The longest the computer may sleep before a meeting ends.
    pub sleep_max_ms: u64,
}

/// A meeting with no speech this long ends.
pub const MEETING_SILENCE_MS: u64 = 900_000;
/// A dictation or a spoken message with no sound this long stops (rule
/// DIC-12.5).
pub const SPEECH_SILENCE_MS: u64 = 30_000;
/// A pause, or a sleep, this long ends a meeting.
pub const PAUSE_MAX_MS: u64 = 1_800_000;

impl Limits {
    /// The limits of a kind; `max_ms` is the kind's longest, which the
    /// preset may only lower.
    pub fn of(kind: &CaptureKind, longest: u64, preset_max_ms: Option<u64>) -> Limits {
        Limits {
            max_ms: longest.min(preset_max_ms.unwrap_or(u64::MAX)),
            silence_ms: match kind {
                CaptureKind::Meeting => Some(MEETING_SILENCE_MS),
                CaptureKind::Dictation | CaptureKind::VoiceInput => Some(SPEECH_SILENCE_MS),
                _ => None,
            },
            pause_max_ms: PAUSE_MAX_MS,
            sleep_max_ms: PAUSE_MAX_MS,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CaptureSource::*;

    // T-AUD-25-1
    #[test]
    fn indicator_key_by_sources() {
        assert_eq!(indicator_key(&[Mic], false), IndicatorKey::Listening);
        assert_eq!(
            indicator_key(&[System], false),
            IndicatorKey::TranscribingSound
        );
        assert_eq!(
            indicator_key(&[Mic, System], false),
            IndicatorKey::TranscribingCall
        );
        assert_eq!(indicator_key(&[Screen], false), IndicatorKey::Watching);
        assert_eq!(indicator_key(&[Mic, System], true), IndicatorKey::Paused);
        assert_eq!(IndicatorKey::TranscribingCall.as_str(), "transcribing_call");
    }

    #[test]
    fn limits_follow_the_kind_and_the_preset_only_lowers() {
        let meeting = Limits::of(&CaptureKind::Meeting, 14_400_000, Some(20_000_000));
        assert_eq!(meeting.max_ms, 14_400_000);
        assert_eq!(meeting.silence_ms, Some(MEETING_SILENCE_MS));
        let dictation = Limits::of(&CaptureKind::Dictation, 1_200_000, Some(60_000));
        let silence = Some(SPEECH_SILENCE_MS);
        assert_eq!((dictation.max_ms, dictation.silence_ms), (60_000, silence));
    }
}
