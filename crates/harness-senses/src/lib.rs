// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isonomic senses: what the assistant may see and hear of the device the
//! person uses (the screen, other apps, sound), as traits the engine
//! implements, with in-memory fakes for tests. No I/O: every reading of
//! the device goes through a trait.
//!
//! Services an engine implements, each with a fake and a contract suite:
//!
//! - [`listener`]: speech from the microphone or the computer, as text;
//! - [`dictation::sink`]: text put where the person is typing, in any app;
//! - [`dictation::keys`]: the keys that start and stop a dictation;
//! - [`screen`]: the person's screen, read, pictured and acted on through
//!   the `computer` kit's tools.
//!
//! And the text side of speech, as pure functions:
//!
//! - [`transcript`]: from what a recogniser returned to numbered segments;
//! - [`dictation`]: from a dictation's segments to the text that is typed.

pub mod audio;
pub mod capture;
pub mod dictation;
mod error;
mod feed;
mod kit;
pub mod listener;
pub mod screen;
pub mod speech;
pub mod transcript;
pub mod watch;
mod words;

pub use dictation::sink::{AppRef, Focus, InsertMethod, Inserted, ScriptedSink, TextSink};
pub use error::{SenseError, SenseResult};
pub use kit::{Hearing, HearingHold, SensesKit};
pub use listener::{EndReason, Heard, ListenSpec, Listener, ScriptedListener, SpeechRole};

/// The text rules of dictation under their earlier path. The functions and
/// `Style` are those of [`crate::dictation`], with its shapes.
#[deprecated(note = "use `harness_senses::dictation` and `harness_core::capture::Style`")]
pub mod dictate {
    pub use crate::dictation::{deliverable, join, polish};
    pub use harness_core::capture::Style;
}

/// The text sink under its earlier path: [`crate::dictation::sink`].
#[deprecated(note = "use `harness_senses::dictation::sink`")]
pub mod sink {
    pub use crate::dictation::sink::*;
}
