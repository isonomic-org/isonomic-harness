// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Speech: the `speech` kit (`audio_transcribe`, `speak`) and what says
//! text aloud. No tool can start a capture: the kit uses the listener's
//! roles, `busy`, `transcribe_file`, `cancel_file` and `forget` only.

pub mod contract;
mod scripted;
mod speaker;
mod stops;
mod tools;

pub use scripted::{voice, ScriptedSpeaker};
pub use speaker::{validate, SpeakSpec, Speaker, Spoken, SpokenEnd, Voice, SPEAK_MAX};
pub use tools::{AudioFile, AudioFiles};

use crate::feed::lock;
use crate::Listener;
use harness_core::future::BoxFuture;
use harness_core::{AppId, CallId, SessionClass, SessionId};
use harness_tools::{Kit, Tool};
use std::any::Any;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use stops::Stops;
use tools::{SpeakTool, TranscribeTool};

/// The rate a voice speaks at when the person chose none, in percent.
const RATE: u8 = 100;

/// What the kit's tools share.
struct Shared {
    files: Arc<dyn AudioFiles>,
    listener: Option<Arc<dyn Listener>>,
    speaker: Option<Arc<dyn Speaker>>,
    hearing: Option<crate::Hearing>,
    voices: Mutex<BTreeMap<AppId, (Option<String>, u8)>>,
    stops: Stops,
}

impl Shared {
    /// A capture has the microphone, or is about to: the senses kit's
    /// [`Hearing`](crate::Hearing) where it is known, else the listener.
    fn hearing(&self) -> bool {
        match (&self.hearing, &self.listener) {
            (Some(h), _) => h.now(),
            (None, Some(l)) => l.busy().is_some(),
            (None, None) => false,
        }
    }

    fn voice(&self, app: &AppId) -> (Option<String>, u8) {
        lock(&self.voices).get(app).cloned().unwrap_or((None, RATE))
    }
}

/// The speech kit: `audio_transcribe` with a listener, `speak` with a
/// speaker.
pub struct SpeechKit(Arc<Shared>);

impl SpeechKit {
    /// A kit over the linked folders; it has no tool until it has a
    /// listener or a speaker.
    pub fn new(files: Arc<dyn AudioFiles>) -> Self {
        SpeechKit(Arc::new(Shared {
            files,
            listener: None,
            speaker: None,
            hearing: None,
            voices: Mutex::default(),
            stops: Stops::default(),
        }))
    }

    fn with(self, change: impl FnOnce(&mut Shared)) -> Self {
        let mut shared = Arc::try_unwrap(self.0).unwrap_or_else(|_| unreachable!("built once"));
        change(&mut shared);
        SpeechKit(Arc::new(shared))
    }

    /// With a listener: `audio_transcribe` is offered.
    pub fn listener(self, l: Arc<dyn Listener>) -> Self {
        self.with(|s| s.listener = Some(l))
    }

    /// What says whether a capture has the microphone: `speak` says
    /// nothing aloud then. Without it the listener's `busy` is asked.
    pub fn hearing(self, h: crate::Hearing) -> Self {
        self.with(|s| s.hearing = Some(h))
    }

    /// With a speaker: `speak` is offered.
    pub fn speaker(self, s: Arc<dyn Speaker>) -> Self {
        self.with(|sh| sh.speaker = Some(s))
    }

    /// What speaks, when something does.
    pub fn speaking(&self) -> Option<&Arc<dyn Speaker>> {
        self.0.speaker.as_ref()
    }

    /// The person's voice and rate for `app`; the model cannot set them.
    pub fn set_voice(&self, app: &AppId, voice: Option<String>, rate: u8) {
        lock(&self.0.voices).insert(app.clone(), (voice, rate));
    }

    /// The voice choice of `app`: `(None, 100)` when never set.
    pub fn voice(&self, app: &AppId) -> (Option<String>, u8) {
        self.0.voice(app)
    }
}

impl Kit for SpeechKit {
    fn name(&self) -> &'static str {
        "speech"
    }

    fn tools(&self, _: &AppId, _: &SessionId, _: &SessionClass) -> Vec<Arc<dyn Tool>> {
        let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
        if self.0.listener.is_some() {
            tools.push(Arc::new(TranscribeTool(self.0.clone())));
        }
        if self.0.speaker.is_some() {
            tools.push(Arc::new(SpeakTool(self.0.clone())));
        }
        tools
    }

    fn stop(&self, session: &SessionId, call: &CallId) {
        self.0.stops.stop(session, call);
    }

    /// A cancelled transcription ends once the listener cancelled its job.
    fn stops_calls(&self) -> bool {
        true
    }

    fn end<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if let Some(s) = &self.0.speaker {
                s.forget(sessions).await;
            }
        })
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            if let Some(s) = &self.0.speaker {
                s.forget(sessions).await;
            }
            if let Some(l) = &self.0.listener {
                l.forget(sessions).await;
            }
            Ok(())
        })
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}
