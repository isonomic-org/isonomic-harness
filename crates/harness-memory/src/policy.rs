// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether memory reaches a session, and whether a write is kept as
//! unchecked.
//!
//! Memory is off when the preset does not enable it, the session was
//! created without it, the app lacks the grant, the person paused it, or
//! the session is not a conversation with the person. Otherwise it is
//! withheld from a remote model the person did not allow, and used.

use crate::Switches;
use harness_core::{MemoryPolicy, MemoryScope, SessionClass};

/// What decides whether memory reaches a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateInputs {
    /// `[memory] enabled` of the preset.
    pub enabled: bool,
    /// The session was created with memory off.
    pub session_off: bool,
    /// The person's switches for the app.
    pub switches: Switches,
    /// The session's class.
    pub class: SessionClass,
    /// The step's model id.
    pub model: String,
}

/// Whether a model id names a remote model: every id that does not start
/// with `local:`.
pub fn is_remote(model: &str) -> bool {
    !model.starts_with("local:")
}

/// `Off`, `Withheld` or `Used`.
pub fn memory_state(inputs: &StateInputs) -> MemoryPolicy {
    let s = &inputs.switches;
    if !inputs.enabled
        || inputs.session_off
        || !s.granted
        || s.paused
        || inputs.class != SessionClass::Interactive
    {
        return MemoryPolicy::Off;
    }
    if is_remote(&inputs.model) && !s.remote_allowed {
        return MemoryPolicy::Withheld;
    }
    MemoryPolicy::Used
}

/// Whether a write is stored tainted: written while the session held
/// untrusted content, and not allowed by the person on a card. A write
/// to the user's or the app's shelf under the flag always asks first, so
/// only the agent's notes are ever tainted.
pub fn taint(scope: &MemoryScope, untrusted: bool, approved: bool) -> bool {
    *scope == MemoryScope::Agent && untrusted && !approved
}
