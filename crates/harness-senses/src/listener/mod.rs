// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Speech as text: the [`Listener`] an engine implements over its
//! microphone and speech model. Sound itself never comes this way.

pub mod contract;
mod roles;
mod scripted;
mod types;

pub use roles::*;
pub use scripted::ScriptedListener;
pub use types::*;

use crate::transcript::{HeardSegment, Source, Term};
use crate::{SenseError, SenseResult};
use harness_core::capture::{CaptureKind, EchoCancel, GapReason, MicMode, Trouble};
use harness_core::future::{ready, BoxFuture, BoxStream};
use harness_core::senses::errors;
use harness_core::{CallId, CaptureId, SessionId};

/// Which speech model to use, by what it is good at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpeechRole {
    /// The best text.
    Accurate,
    /// The quickest text.
    Fast,
    /// The most languages.
    Wide,
}

impl SpeechRole {
    /// The role with this name.
    pub fn named(name: &str) -> Option<Self> {
        let all = [SpeechRole::Accurate, SpeechRole::Fast, SpeechRole::Wide];
        all.into_iter().find(|r| r.as_str() == name)
    }

    /// Its name in the log.
    pub fn as_str(self) -> &'static str {
        match self {
            SpeechRole::Accurate => "accurate",
            SpeechRole::Fast => "fast",
            SpeechRole::Wide => "wide",
        }
    }
}

/// What to listen to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListenSpec {
    /// The session the capture belongs to.
    pub session: SessionId,
    /// The capture.
    pub capture: CaptureId,
    /// Where to listen; at least one, none twice.
    pub sources: Vec<Source>,
    /// The speech model to use.
    pub role: SpeechRole,
    /// The language spoken, as a language tag. Pass it whenever it is
    /// known: recognisers guess badly from a short clip.
    pub language: Option<String>,
    /// The person's own words, for a recogniser that takes hints.
    pub vocabulary: Vec<Term>,
    /// Ask for [`Heard::Partial`] where the machine can give it.
    pub partials: bool,
    /// How the microphone's echo of the speakers is handled, made concrete
    /// by [`echo_default`](crate::audio::echo_default).
    pub echo_cancel: EchoCancel,
    /// What the capture is for.
    pub kind: CaptureKind,
    /// The input device's id; `None` follows the system.
    pub device: Option<String>,
    /// Speech starts at this probability, in percent.
    pub start_percent: u8,
    /// Silence is under this probability, in percent.
    pub end_percent: u8,
    /// On `stop`, keep hearing at least and at most this long: `(200,
    /// 600)` for dictation and voice input, `(0, 0)` for a meeting.
    pub tail_ms: (u16, u16),
    /// What the computer's sound covers.
    pub scope: SystemScope,
}

/// One thing a capture heard. Times count from the capture's start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// How loud it is, 0 to 100; at most ten a second for a source.
    Level {
        /// Where.
        source: Source,
        /// How loud.
        level: u8,
    },
    /// The utterance so far; replaces the source's last partial.
    Partial {
        /// Where.
        source: Source,
        /// The words so far.
        text: String,
    },
    /// A finished stretch of speech.
    Final(HeardSegment),
    /// Sound that was dropped and will not be transcribed.
    Lost {
        /// Where.
        source: Source,
        /// Where it starts, from the capture's start.
        at_ms: u64,
        /// How much.
        ms: u64,
    },
    /// The first real sound of a source arrived.
    Ready {
        /// Where.
        source: Source,
        /// When.
        at_ms: u64,
    },
    /// A stretch with nothing to hear: silent, paused, slept or rebuilt;
    /// never lost.
    Gap {
        /// Where.
        source: Source,
        /// Where it starts.
        at_ms: u64,
        /// How long.
        ms: u64,
        /// Why.
        reason: GapReason,
    },
    /// A warning for the person.
    Trouble {
        /// Where.
        source: Source,
        /// What.
        kind: Trouble,
    },
    /// The microphone was opened again in another mode.
    MicMode {
        /// When.
        at_ms: u64,
        /// The new mode.
        mode: MicMode,
    },
    /// Segments under 250 ms of speech were dropped before recognition.
    Short {
        /// How many, since the last such item.
        count: u32,
    },
    /// Listening is over. Always the last item, exactly once.
    Ended(EndReason),
}

/// Why listening ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EndReason {
    /// [`Listener::stop`] was asked and everything heard is transcribed.
    Stopped,
    /// [`Listener::cancel`] or [`Listener::forget`] was asked.
    Cancelled,
    /// It broke. What was heard before stands.
    Failed(SenseError),
}

/// Listens and writes down what it hears. One capture at a time holds the
/// device's sound.
///
/// [`contract`] is the suite every implementation passes.
pub trait Listener: Send + Sync {
    /// Begin listening. A source's finals come in the order they were
    /// said, and the stream ends with exactly one [`Heard::Ended`].
    /// `capture.busy` while another capture listens; `speech.no_model` for
    /// a role that [`roles`](Self::roles) does not list. The caller passes
    /// at least one source and none twice.
    ///
    /// Dropping the stream cancels the capture: the device stops listening
    /// and is free. Dropping this future before it answers leaves nothing
    /// listening.
    fn start(&self, spec: ListenSpec) -> BoxFuture<'_, SenseResult<BoxStream<'static, Heard>>>;

    /// Stop capturing. What was already said is still transcribed, then
    /// `Ended(Stopped)`. Returns without waiting for that. Nothing happens
    /// for a capture that is not listening.
    fn stop<'a>(&'a self, session: &'a SessionId, capture: &'a CaptureId) -> BoxFuture<'a, ()>;

    /// Stop, and drop what is not yet transcribed or not yet read from the
    /// stream: no final follows, only `Ended(Cancelled)`. The same for a
    /// capture that is stopping or that broke, until its `Ended` is read.
    /// Nothing happens for any other capture.
    fn cancel<'a>(&'a self, session: &'a SessionId, capture: &'a CaptureId) -> BoxFuture<'a, ()>;

    /// The roles on this machine and their state.
    fn roles(&self) -> Vec<RoleInfo>;

    /// The capture that holds the device: from its start until its `Ended`
    /// is read or its stream is dropped, also while it is stopping.
    fn busy(&self) -> Option<(SessionId, CaptureId)>;

    /// These sessions ended: cancel their captures and file jobs, and keep
    /// nothing.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()>;

    /// Close the devices of a meeting; segments already heard are still
    /// given. A listener that cannot pause says `senses.unsupported`.
    fn pause<'a>(&'a self, _: &'a SessionId, _: &'a CaptureId) -> BoxFuture<'a, SenseResult<()>> {
        ready(Err(unsupported()))
    }

    /// Open the same sources and scope again.
    fn resume<'a>(&'a self, _: &'a SessionId, _: &'a CaptureId) -> BoxFuture<'a, SenseResult<()>> {
        ready(Err(unsupported()))
    }

    /// The input devices. Empty without the microphone permission.
    fn inputs(&self) -> Vec<InputDevice> {
        Vec::new()
    }

    /// The permissions, the system path, the route and a call. Opens
    /// nothing.
    fn status(&self) -> ListenerStatus {
        ListenerStatus::default()
    }

    /// The text of a range of an audio file. Waits behind live captures;
    /// `speech.busy` when four jobs wait.
    fn transcribe_file<'a>(&'a self, _: &'a FileAsk) -> BoxFuture<'a, SenseResult<FileText>> {
        ready(Err(unsupported()))
    }

    /// Drop a file job; it ends within a second.
    fn cancel_file<'a>(&'a self, _: &'a SessionId, _: &'a CallId) -> BoxFuture<'a, ()> {
        ready(())
    }
}

fn unsupported() -> SenseError {
    SenseError::new(errors::SENSES_UNSUPPORTED, "This listener cannot do that.")
}
