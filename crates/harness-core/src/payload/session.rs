// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The payloads that say what a session is: `session.start` and
//! `session.status`, with the parts they name.

use super::is_zero32;
use crate::class::SessionClass;
use crate::error::is_false;
use crate::ids::*;
use crate::kinds::*;
use serde::{Deserialize, Serialize};

/// `session.start`: what the session is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionStart {
    /// Interactive, autonomous or delegated.
    pub class: SessionClass,
    /// The owner app.
    pub app: AppId,
    /// Who the session acts for.
    pub principal: Principal,
    /// The preset it was created from.
    pub preset: PresetRef,
    /// For a delegated session: the parent session and the call that made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ParentRef>,
    /// The hardware profile, which picks the title and compaction paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Profile>,
    /// The model the person picked for this session, replacing the
    /// preset's. Absent: the preset's model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The limits the session was created with, which tighten its
    /// preset's for every turn. Absent: the preset's limits alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<StartLimits>,
    /// The UI components the app offered the session at creation
    /// (`docs/components.md`). Absent: the preset's, as listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub components: Option<crate::components::Components>,
    /// Whether this session's requests frame outside content
    /// (`harness_core::frame`). Left out when false: a log without it
    /// builds its requests as before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside_frame: bool,
    /// The preset's policy as it was at creation. On load the session
    /// runs on the stricter of this and the host's ceiling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<StartPolicy>,
    /// The session was created with memory off (revision 9).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub memory_off: bool,
    /// The flags the session starts with; absent means both clear
    /// (revision 10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<StartFlags>,
    /// How many delegations lie between this session and its root; 0 for
    /// a session without a parent (revision 10).
    #[serde(default, skip_serializing_if = "is_zero32")]
    pub depth: u32,
}

/// The policy flags a session starts with (a helper starts with its
/// parent's).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartFlags {
    /// Private data has been read.
    #[serde(default, skip_serializing_if = "is_false")]
    pub private: bool,
    /// Untrusted content has been read.
    #[serde(default, skip_serializing_if = "is_false")]
    pub untrusted: bool,
}

/// A preset's policy, as a session's start records it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartPolicy {
    /// The autonomy level: `strict`, `supervised` or `trusted`.
    pub autonomy: String,
    /// Tools pre-approved for outward action.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allow_outward: Vec<String>,
    /// The preset's deny rules.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deny: Vec<crate::access::DenyRule>,
}

/// Limits a session was created with: each one given is the most a turn
/// of the session may use, where it is tighter than the preset's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartLimits {
    /// Tokens (input plus output).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    /// Model steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<u64>,
    /// Wall time, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_ms: Option<u64>,
    /// Cost, in micro-units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_micros: Option<u64>,
}

impl StartLimits {
    /// Whether it sets no limit at all.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Who a session acts for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Principal {
    /// A person or an agent.
    pub kind: PrincipalKind,
    /// The agent's key id, for an agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// A preset and its version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetRef {
    /// The preset.
    pub id: PresetId,
    /// Its version.
    pub version: u32,
}

/// The parent of a delegated session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParentRef {
    /// The parent session.
    pub session: SessionId,
    /// The parent's tool call that created this session.
    pub call: CallId,
}

/// `session.status`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionStatus {
    /// The new status.
    pub status: Status,
    /// Why, in a short sentence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// For awaiting client: the calls waiting on the app.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<CallId>,
    /// For awaiting client: when those calls time out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<Millis>,
    /// The session's mode from the next step on, when this event changes
    /// it (revision 10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
}
