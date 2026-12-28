// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What goes into a capture, and what is seen of one.

use harness_core::capture::*;
use harness_core::*;
use harness_senses::listener::ListenInfo;
use harness_senses::transcript::Term;
use harness_senses::{Heard, SpeechRole};

/// A capture as it is asked for. The default is a dictation from the
/// microphone, with nothing else said.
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
    /// A dictation's or a spoken message's text settings, as the app keeps
    /// them; `None` for the defaults.
    pub dictation: Option<DictationSpec>,
}

impl Default for CaptureSpec {
    fn default() -> Self {
        CaptureSpec {
            kind: CaptureKind::Dictation,
            sources: vec![CaptureSource::Mic],
            role: None,
            language: None,
            vocabulary: Vec::new(),
            title: None,
            dictation: None,
        }
    }
}

/// Where a dictation's text is aimed, as far as the loop may know it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The app; `None`: no focus could be read.
    pub app: Option<AppRef>,
    /// The field's role.
    pub field: Option<String>,
    /// The style for that app.
    pub style: Style,
    /// A refusal already known from the focus (`typing.secure_field`,
    /// `typing.protected_app`, `typing.no_field`, `senses.not_permitted`,
    /// or the code of a focus read that failed).
    pub refuses: Option<&'static str>,
}

/// What the host's delivery did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryReport {
    /// The outcome.
    pub outcome: DeliveryOutcome,
    /// The app at delivery (for a redelivery: the new place).
    pub app: Option<AppRef>,
    /// The field's role at delivery.
    pub field: Option<String>,
    /// The method, from the sink's answer.
    pub method: Option<InsertMethod>,
    /// Characters that reached the field.
    pub chars: u32,
    /// What became of the clipboard, for a paste.
    pub clipboard: Option<ClipboardEnd>,
    /// The text after `fit` and `deliverable`, as typed or kept.
    pub text: String,
    /// The refusal or failure.
    pub error: Option<ErrorInfo>,
    /// True when this answers a redelivery.
    pub redelivery: bool,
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
    /// The focus the text is for, read by the host. It may arrive at the
    /// start and again at the stop; the preset's `target` says which one
    /// counts.
    Target {
        /// The capture.
        capture: CaptureId,
        /// Where.
        target: Target,
    },
    /// The key locked the capture hands-free.
    Locked {
        /// The capture.
        capture: CaptureId,
    },
    /// The host finished [`Output::Deliver`](crate::Output::Deliver) or
    /// [`Output::Copy`](crate::Output::Copy), or a redelivery.
    Delivered {
        /// The capture.
        capture: CaptureId,
        /// The generation the output carried; a redelivery's is 0.
        generation: u32,
        /// How it went.
        report: DeliveryReport,
    },
    /// The person removed this capture's text: `capture.redacted` is
    /// written; the host then writes the log over.
    Redact {
        /// The capture.
        capture: CaptureId,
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
    /// It waits for the microphone's first sound.
    Starting,
    /// It listens.
    Listening,
    /// It listens hands-free.
    Locked,
    /// It was stopped; the rest is being written down.
    Transcribing,
    /// A model cleans up its text.
    Polishing,
    /// Its text is being typed.
    Inserting,
    /// Its text is typed, kept or copied.
    Done,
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
    /// Seconds left before a dictation's cap, in its last 30 seconds.
    pub remaining_s: Option<u16>,
    /// A notice for the person, by code (rule DIC-08.2).
    pub notice: Option<String>,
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
