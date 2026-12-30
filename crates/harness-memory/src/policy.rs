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
use harness_core::access::GrantAnswer;
use harness_core::kits::memory::{NOTES, SAVED};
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

/// Why a session that is not a conversation is refused a change of the
/// saved memories.
pub const NOT_A_CONVERSATION: &str =
    "Only a conversation with the person can change saved memories.";

/// The grant answer for a memory tool call on `scope_id` (`saved`,
/// `notes` or `sessions`): a change of the saved memories outside a
/// conversation is denied; a change of the saved memories while the
/// session holds untrusted content asks; a change of the agent's notes,
/// and every read, is allowed. The host judges every forget on `saved`
/// (its shelf is known only when it runs), so a forget asks under the
/// flag whatever it removes. `state` is answered at run (`memory.off`),
/// so it decides nothing here.
pub fn answer(
    scope_id: &str,
    modifies: bool,
    state: &MemoryPolicy,
    class: &SessionClass,
    untrusted: bool,
) -> GrantAnswer {
    let _ = state;
    if !modifies {
        return GrantAnswer::Allow;
    }
    if scope_id == SAVED && *class != SessionClass::Interactive {
        return GrantAnswer::Deny(NOT_A_CONVERSATION.into());
    }
    match (scope_id, untrusted) {
        (_, false) => GrantAnswer::Allow,
        (NOTES, true) => GrantAnswer::Allow,
        _ => GrantAnswer::Ask,
    }
}
