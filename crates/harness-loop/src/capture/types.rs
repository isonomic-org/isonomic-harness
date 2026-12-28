// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What goes into a capture, and what is seen of one.

use harness_core::capture::*;
use harness_core::*;
use harness_senses::listener::ListenInfo;
use harness_senses::transcript::Term;
use harness_senses::{Focus, Heard, Inserted, SenseError, SpeechRole};

/// A capture as it is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureSpec {
    /// What it is for.
    pub kind: CaptureKind,
    /// What it listens to: the microphone for a dictation or a spoken
    /// message; the computer's sound, or both, for a meeting.
    pub sources: Vec<CaptureSource>,
    /// The speech model's role; `None` for the preset's first one that the
    /// machine has.
    pub role: Option<SpeechRole>,
    /// The language spoken, as a language tag. Pass it whenever it is
    /// known.
    pub language: Option<String>,
    /// The person's own words.
    pub vocabulary: Vec<Term>,
    /// A meeting's title.
    pub title: Option<String>,
}

/// One input about a capture. The host has checked who asks.
#[derive(Clone, Debug, PartialEq)]
pub enum CaptureInput {
    /// Start one: writes `capture.start`, which names its id.
    Start {
        /// What was asked for.
        spec: CaptureSpec,
        /// The speech model's role it runs with.
        role: SpeechRole,
        /// The longest it may run.
        max_ms: u64,
        /// Who started it.
        by: Decider,
        /// What the listener opened.
        opened: Opened,
    },
    /// It heard something.
    Heard {
        /// The capture.
        capture: CaptureId,
        /// What.
        heard: Heard,
    },
    /// The person stopped it.
    Stop {
        /// The capture.
        capture: CaptureId,
        /// Throw it away.
        discard: bool,
        /// What the person typed beside it, for its finish.
        notes: Option<String>,
    },
    /// The listener, the indicator or the helper broke: the capture ends
    /// failed at once and its finish does not run.
    Fail {
        /// The capture.
        capture: CaptureId,
        /// What broke.
        error: ErrorInfo,
    },
    /// Run the finish of an ended capture again: a capture turn with its
    /// transcript, read from the log.
    Finish {
        /// The capture.
        capture: CaptureId,
        /// What the person typed beside it.
        notes: Option<String>,
    },
    /// A permission it needs is gone.
    Revoked {
        /// The capture.
        capture: CaptureId,
    },
    /// Where the text would go, read as the person stopped.
    Focused {
        /// The capture.
        capture: CaptureId,
        /// The place, or why there is none.
        at: Result<Focus, SenseError>,
    },
    /// The text is typed from here on. Asked right before: refused when the
    /// person threw it away meanwhile, and then nothing may be typed.
    Typing {
        /// The capture.
        capture: CaptureId,
    },
    /// What became of [`Output::Deliver`].
    Delivered {
        /// The capture.
        capture: CaptureId,
        /// How it went.
        result: Result<Inserted, SenseError>,
    },
    /// End every capture of the session as interrupted: the session is
    /// archived, or the engine stops.
    Interrupt,
    /// A screen watch or a meeting is paused until this time, or resumed
    /// with `None`. A watch's pauses are not events: their sum goes in its
    /// `capture.end`. A meeting's pause is written as a `capture.gap` when
    /// it ends; one that reaches its time stops the meeting at its limit.
    Paused {
        /// The capture.
        capture: CaptureId,
        /// The end of the pause.
        until: Option<Millis>,
    },
    /// The desktop ended a screen watch: its `capture.end` is written. A
    /// watch the loop stopped (at its limit) keeps the stop's reason.
    Watched {
        /// The capture.
        capture: CaptureId,
        /// Why it ended.
        reason: CaptureStop,
        /// The glances the desktop took.
        glances: u32,
        /// The time the desktop paused it, its own pauses (a locked
        /// screen) included.
        paused_ms: u64,
        /// What failed, for `failed` and `revoked`.
        error: Option<ErrorInfo>,
    },
}

/// What a capture is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapturePhase {
    /// It listens.
    Listening,
    /// It was stopped; the rest is being written down.
    Transcribing,
    /// Its text is being typed.
    Inserting,
    /// A meeting is paused.
    Paused,
}

/// What a listener opened, as the host learnt it at the start.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opened {
    /// The microphone, device and system path.
    pub info: ListenInfo,
    /// The machine's speech model is slow.
    pub slow: bool,
    /// The vocabulary was cut to its limits.
    pub vocabulary_cut: bool,
}

/// Live news of a capture. Never stored, and lost when a subscriber is
/// slow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureDelta {
    /// The session.
    pub session: SessionId,
    /// The capture.
    pub capture: CaptureId,
    /// The last event before it.
    pub after_seq: Seq,
    /// Where it was heard, for a level or a partial.
    pub source: Option<CaptureSource>,
    /// How loud it is, 0 to 100.
    pub level: Option<u8>,
    /// The utterance so far; replaces the source's last one.
    pub partial: Option<String>,
    /// What the capture does from now on.
    pub phase: Option<CapturePhase>,
    /// Something is wrong with the sound of `source`.
    pub trouble: Option<Trouble>,
    /// How far behind the speech model is.
    pub queued_ms: Option<u32>,
}

/// An open capture, as a list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureInfo {
    /// The session.
    pub session: SessionId,
    /// The capture.
    pub capture: CaptureId,
    /// What it is for.
    pub kind: CaptureKind,
    /// What it listens to.
    pub sources: Vec<CaptureSource>,
    /// When it started.
    pub started_at: Millis,
    /// When a screen watch's pause ends, while it is paused.
    pub paused_until: Option<Millis>,
    /// How many `transcript` events it has.
    pub segments: u32,
    /// What it is doing.
    pub phase: CapturePhase,
}
