// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Captures: a recording of the screen or of sound that a person starts,
//! and the events that record one (schema parts `capture.v1.json`,
//! revisions 3 and 14, and `capture-dictation.v1.json`, revision 15).
//!
//! A capture's events carry no `turn` and no `step`, may stand anywhere
//! after `session.start`, and are never part of what a model reads. Sound
//! and pictures are never recorded, only text.

use serde::{Deserialize, Serialize};

mod dictation;
mod events;
mod tag;

pub use crate::ids::CaptureId;
pub use dictation::*;
pub use events::*;
pub use tag::language_tag;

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
    /// What became of a dictation's text. `ok`, `empty` and `unknown` are
    /// revision 3's and are no longer written; the others are revision 15.
    DeliveryOutcome {
        /// Revision 3: it was put where the person was typing.
        Ok,
        /// Revision 3: there was no text to put anywhere.
        Empty,
        /// A rule refused it; `error` has the code.
        Refused,
        /// Every method failed; none of it is there.
        Failed,
        /// Revision 3: all or part of it may be there.
        Unknown,
        /// Typed and confirmed (revision 15).
        Inserted,
        /// Sent; the app did not confirm (revision 15).
        Unconfirmed,
        /// No field took text; kept for copying (revision 15).
        Kept,
        /// Put on the clipboard by the preset's choice (revision 15).
        Copied,
        /// The person cancelled after listening ended (revision 15).
        Cancelled,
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

/// An app on the person's computer.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AppRef {
    /// Its identifier on the operating system.
    pub id: String,
    /// Its name, for the person.
    pub name: String,
}

open_enum!(
    /// Why a stretch of a capture has no text.
    GapReason {
        /// Sound existed and was dropped.
        Lost,
        /// The person paused the capture.
        Paused,
        /// The computer slept.
        Slept,
        /// The source was open and quiet: nothing was playing.
        Silent,
        /// The source was being opened again.
        Rebuilt,
    }
);

open_enum!(
    /// How the microphone's echo of the speakers is handled.
    EchoCancel {
        /// Decided from the sources and where sound comes out.
        Auto,
        /// Always through the system's voice processing.
        On,
        /// Never.
        Off,
    }
);

open_enum!(
    /// How the microphone was opened.
    MicMode {
        /// Plain.
        Raw,
        /// Through the system's voice processing.
        Voice,
    }
);

open_enum!(
    /// How the computer's sound is read.
    SystemPath {
        /// A tap on other processes' output.
        Tap,
        /// The sound of the screen-capture path, no picture.
        Screen,
        /// Loopback of the output device (reserved).
        Loopback,
        /// The monitor of the output sink (reserved).
        Monitor,
    }
);

open_enum!(
    /// A warning for the person while a capture runs. Never stored.
    Trouble {
        /// The microphone drops out between words.
        Dropouts,
        /// The computer's sound is silent while another app plays.
        SilentWhilePlaying,
        /// The device or where sound comes out changed.
        DeviceChanged,
        /// Transcription is behind; old sound is being dropped.
        Slow,
    }
);
