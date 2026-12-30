// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a listener reports beside what it hears: its speech roles, the
//! input devices, the permissions, what it opened, and file jobs.

use super::SpeechRole;
use harness_core::capture::AppRef;
use harness_core::capture::{MicMode, SystemPath};
use harness_core::{CallId, SessionId};

/// What the computer's sound covers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SystemScope {
    /// Every app but the product.
    #[default]
    All,
    /// One app, by its identifier.
    App(String),
}

/// What a listener opened, for `capture.start`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListenInfo {
    /// How the microphone was opened.
    pub mic_mode: Option<MicMode>,
    /// The input device's name; never its identifier.
    pub device: Option<String>,
    /// The device asked for was missing; the default is used.
    pub device_fallback: bool,
    /// `mix`, or the number of the one input channel used.
    pub channel: Option<String>,
    /// The app's identifier, or `all`.
    pub system_scope: Option<String>,
    /// How the computer's sound is read.
    pub system_path: Option<SystemPath>,
    /// An app's sound was asked and could not be had.
    pub scope_fallback: bool,
}

/// How an input device is attached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    /// Part of the computer.
    BuiltIn,
    /// By cable.
    Usb,
    /// Without one.
    Bluetooth,
    /// Software.
    Virtual,
}

/// An input device. `id` is stable across restarts and never logged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputDevice {
    /// The system's identifier.
    pub id: String,
    /// Its name, for the person.
    pub name: String,
    /// How it is attached.
    pub transport: Transport,
    /// It is the system's default.
    pub default: bool,
}

/// Why a role failed to prepare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailReason {
    /// No network.
    Network,
    /// A name did not resolve.
    Dns,
    /// It took too long.
    Timeout,
    /// A certificate was refused.
    Certificate,
    /// A server refused.
    Http,
    /// The file is not what it should be.
    Integrity,
    /// No room on the disk.
    Storage,
    /// Not enough memory.
    Memory,
    /// Something else.
    Unknown,
}

/// Whether a role can serve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoleState {
    /// Not on this machine yet.
    Unprepared,
    /// Being fetched; only the person starts that.
    Downloading {
        /// Bytes so far.
        done_bytes: u64,
        /// All of them, when known.
        total_bytes: Option<u64>,
    },
    /// Being checked.
    Checking,
    /// Being loaded.
    Loading,
    /// Ready.
    Ready,
    /// On disk, loaded when a capture starts.
    Standby,
    /// It failed.
    Failed(FailReason),
}

/// One speech role on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleInfo {
    /// The role.
    pub role: SpeechRole,
    /// Its model is on this machine.
    pub installed: bool,
    /// Whether it can serve.
    pub state: RoleState,
    /// Work time over sound length, in thousandths; `None` until measured.
    pub rtf: Option<u16>,
    /// It can send partial text on this machine.
    pub partials: bool,
    /// Language tags, or `*` for any.
    pub languages: Vec<String>,
    /// It runs on this machine. A role with `false` is never chosen.
    pub local: bool,
}

impl RoleInfo {
    /// A role that is installed, ready, local and serves every language.
    pub fn ready(role: SpeechRole, partials: bool) -> Self {
        RoleInfo {
            role,
            installed: true,
            state: RoleState::Ready,
            rtf: None,
            partials,
            languages: vec!["*".into()],
            local: true,
        }
    }
}

/// Where sound comes out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    /// Out loud: the microphone may hear it.
    Speakers,
    /// Into the person's ears.
    Headphones,
    /// Not known.
    #[default]
    Unknown,
}

/// An operating-system permission as far as it can be known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Permission {
    /// Given.
    Granted,
    /// Refused.
    Denied,
    /// Not known.
    #[default]
    Unknown,
}

/// What a listener can do now. Opens nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListenerStatus {
    /// The microphone permission.
    pub microphone: Permission,
    /// How the computer's sound would be read; `None`: it cannot be.
    pub system_audio: Option<SystemPath>,
    /// `Unknown` until a tap has delivered a sound.
    pub system_permission: Permission,
    /// Where sound comes out.
    pub route: Route,
    /// Another app holds the microphone (a call), within the last 60 s.
    pub call_app: Option<AppRef>,
}

/// A range of an audio file to turn into text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileAsk {
    /// The session that asks.
    pub session: SessionId,
    /// The tool call.
    pub call: CallId,
    /// The resolved path, for the speech worker only.
    pub path: String,
    /// The first second.
    pub start_s: u32,
    /// How many seconds.
    pub limit_s: u32,
}

/// The text of that range.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileText {
    /// The file's length in seconds.
    pub total_s: u32,
    /// The range covered.
    pub from_s: u32,
    /// Its end.
    pub to_s: u32,
    /// The language heard.
    pub language: Option<String>,
    /// The start second and the text of each paragraph, in order.
    pub paragraphs: Vec<(u32, String)>,
}
