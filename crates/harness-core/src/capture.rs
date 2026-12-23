// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Captures: a recording of the screen or of sound that a person starts.
//! What kind a capture is and what it records; the events come later
//! (schema part `capture.v1.json`).

use serde::{Deserialize, Serialize};

pub use crate::ids::CaptureId;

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
