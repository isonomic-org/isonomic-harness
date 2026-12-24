// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Speech as text: the [`Listener`] an engine implements over its
//! microphone and speech model. Sound itself never comes this way.

pub mod contract;
mod scripted;

pub use scripted::ScriptedListener;

use crate::transcript::{HeardSegment, Source, Term};
use crate::{SenseError, SenseResult};
use harness_core::future::{BoxFuture, BoxStream};
use harness_core::{CaptureId, SessionId};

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
    /// Take the computer's own sound out of the microphone's.
    pub echo_cancel: bool,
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
        /// How much.
        ms: u64,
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

    /// The roles this machine can serve now, and whether each gives
    /// partials.
    fn roles(&self) -> Vec<(SpeechRole, bool)>;

    /// The capture that holds the device: from its start until its `Ended`
    /// is read or its stream is dropped, also while it is stopping.
    fn busy(&self) -> Option<(SessionId, CaptureId)>;

    /// These sessions ended: cancel their captures and keep nothing.
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()>;
}
