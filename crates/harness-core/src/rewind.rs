// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `session.rewind` (revision 10): going back to before a turn, or
//! undoing that, written to the session that goes on.

use crate::approval::Decider;
use crate::ids::{CallId, SessionId, TurnId};
use serde::{Deserialize, Serialize};

fn is_zero32(n: &u32) -> bool {
    *n == 0
}

open_enum!(
    /// What a rewind takes back.
    RewindWhat {
        /// The conversation and the files.
        Both,
        /// The conversation only.
        Conversation,
        /// The files only.
        Files,
    }
);

/// `session.rewind`: a rewind, or the undoing of one, written to the
/// session that goes on (the fork for `both` and `conversation`, the same
/// session for `files`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rewound {
    /// The rewind's id, unique in the session: `rwd_0001`, `rwd_0002`.
    pub rewind: String,
    /// The turn the session went back to before.
    pub before: TurnId,
    /// What was taken back.
    pub what: RewindWhat,
    /// The session rewound, when this event is in its fork.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<SessionId>,
    /// The changing calls whose changes were undone, in the order undone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undone: Vec<CallId>,
    /// File changes left as they are.
    #[serde(default, skip_serializing_if = "is_zero32")]
    pub kept: u32,
    /// Calls after the boundary that cannot be undone.
    #[serde(default, skip_serializing_if = "is_zero32")]
    pub not_reversible: u32,
    /// Background processes stopped.
    #[serde(default, skip_serializing_if = "is_zero32")]
    pub stopped: u32,
    /// The rewind this event undoes; absent on a rewind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undoes: Option<String>,
    /// Who asked for it.
    pub by: Decider,
}
