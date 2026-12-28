// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dictation keys (rules 7.1 to 7.5, 7.13): a pure state machine
//! driven by key edges with the events' own times, the chords a person may
//! bind, the key's health under secure keyboard entry, and the port an
//! engine implements over the helper.

mod chord;
pub mod contract;
mod driver;
mod machine;
mod port;

pub use chord::{default_set, key_health, validate, validate_set, Chord, KeyError, KeyState};
pub use driver::{CancelConfirm, KeyDriver};
pub use machine::KeyMachine;
pub use port::{KeyFrame, KeyPort, ScriptedKeys};

/// How a binding's presses and releases map to a capture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Held while speaking; a short press is thrown away.
    Hold,
    /// One press starts, the next stops.
    Toggle,
    /// Held while speaking, or tapped to go on hands-free.
    #[default]
    HoldOrTap,
}

/// What a binding is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Binding {
    /// Start a dictation.
    Dictate,
    /// Start a dictation cleaned up by the model.
    DictatePolish,
    /// Throw the running dictation away.
    Cancel,
    /// Insert the last dictation again.
    PasteLast,
}

impl Binding {
    /// Its name in settings and errors.
    pub fn as_str(self) -> &'static str {
        match self {
            Binding::Dictate => "dictate",
            Binding::DictatePolish => "dictate_polish",
            Binding::Cancel => "cancel",
            Binding::PasteLast => "paste_last",
        }
    }

    fn starts(self) -> bool {
        matches!(self, Binding::Dictate | Binding::DictatePolish)
    }
}

/// The person's key settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeySettings {
    /// Default `HoldOrTap`.
    pub mode: Mode,
    /// Default 300; 150 to 1,000.
    pub hold_ms: u16,
    /// Default false; only read in `Mode::Hold`.
    pub double_tap_lock: bool,
    /// Default 300; 200 to 500.
    pub double_tap_ms: u16,
}

impl Default for KeySettings {
    fn default() -> Self {
        KeySettings {
            mode: Mode::HoldOrTap,
            hold_ms: 300,
            double_tap_lock: false,
            double_tap_ms: 300,
        }
    }
}

impl KeySettings {
    /// Clamp each number into its range.
    pub fn clamped(self) -> Self {
        KeySettings {
            hold_ms: self.hold_ms.clamp(150, 1_000),
            double_tap_ms: self.double_tap_ms.clamp(200, 500),
            ..self
        }
    }
}

/// One key edge from the helper. `at_ms` is the event's own time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEdge {
    /// The binding whose chord went down or up.
    pub binding: Binding,
    /// Down, or up.
    pub down: bool,
    /// When the event happened, on the helper's clock.
    pub at_ms: u64,
    /// True for an edge that does not come from a physical key (a switch
    /// device): never debounced.
    pub external: bool,
}

/// What the engine must do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyEffect {
    /// Start a capture. `pressed_at`: the press it answers. `locked`: it
    /// begins hands-free. `polish`: the press was `DictatePolish`.
    Start {
        /// The binding.
        binding: Binding,
        /// The press it answers.
        pressed_at: u64,
        /// It begins hands-free.
        locked: bool,
        /// The press was `DictatePolish`.
        polish: bool,
    },
    /// The running capture became hands-free.
    Lock {
        /// The binding.
        binding: Binding,
    },
    /// Stop and deliver.
    Stop {
        /// The binding.
        binding: Binding,
    },
    /// Stop and discard: too short. Shows the notice `too_short`.
    Discard {
        /// The binding.
        binding: Binding,
    },
    /// Stop and discard by the person's cancel.
    Cancel {
        /// The binding.
        binding: Binding,
    },
    /// Insert the last dictation here (a redelivery).
    PasteLast,
    /// Show a notice with no capture: `key_blocked`, `busy`, `confirm_cancel`.
    Notice(&'static str),
}
