// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isonomic senses: what the assistant may see and hear of the device the
//! person uses (the screen, other apps, sound), as traits the engine
//! implements, with in-memory fakes for tests. No I/O: every reading of
//! the device goes through a trait.
//!
//! Three services an engine implements, each with a fake and a contract
//! suite:
//!
//! - [`listener`]: speech from the microphone or the computer, as text;
//! - [`sink`]: text put where the person is typing;
//! - [`screen`]: the person's screen, read, pictured and acted on through
//!   the `computer` kit's tools.
//!
//! And the text side of speech, as pure functions:
//!
//! - [`transcript`]: from what a recogniser returned to numbered segments;
//! - [`dictate`]: from a dictation's segments to the text that is typed.
//!
//! ```
//! use harness_senses::dictate::{self, Style};
//! use harness_senses::transcript::{Assembler, HeardSegment, Source, Term};
//!
//! let mut assembler = Assembler::new(vec![Term::from("Maya")]);
//! let heard = HeardSegment {
//!     source: Source::Mic,
//!     start_ms: 200,
//!     end_ms: 3_400,
//!     text: "hi mayya, um, the twelfth works".into(),
//!     language: Some("en".into()),
//!     ..HeardSegment::default()
//! };
//! let segments: Vec<_> = assembler.take(heard).into_iter().collect();
//! let said = dictate::join(&segments);
//! assert_eq!(
//!     dictate::polish(&said, Style::Sentences, "en"),
//!     "Hi Maya the twelfth works. "
//! );
//! ```

pub mod audio;
pub mod capture;
pub mod dictate;
pub mod dictation;
mod error;
mod feed;
mod kit;
pub mod listener;
pub mod screen;
pub mod sink;
pub mod speech;
pub mod transcript;
pub mod watch;
mod words;

pub use error::{SenseError, SenseResult};
pub use kit::{Hearing, HearingHold, SensesKit};
pub use listener::{EndReason, Heard, ListenSpec, Listener, ScriptedListener, SpeechRole};
pub use sink::{AppRef, Focus, InsertMethod, Inserted, ScriptedSink, TextSink};
