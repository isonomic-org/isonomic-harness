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

pub use error::{SenseError, SenseResult};
pub use kit::{Hearing, HearingHold, SensesKit};
pub use listener::{EndReason, Heard, ListenSpec, Listener, ScriptedListener, SpeechRole};
