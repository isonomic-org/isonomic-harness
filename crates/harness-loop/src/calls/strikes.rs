// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Bad-call strikes: a step whose calls were all refused before they could
//! run is a strike; a step with one valid call clears them. Three in a row
//! end the turn, so a model that cannot call a tool stops trying.

use crate::machine::Session;
use crate::*;
use harness_core::kits::runtime::tool_errors;

/// Strikes in a row that end the turn.
pub(crate) const STRIKES: u32 = 3;
/// Message of `loop.bad_calls`.
pub(crate) const BAD_CALLS: &str =
    "The model could not make a valid tool call three times in a row.";

impl Session {
    /// A step with calls ended: count it. True when the turn ended.
    pub(crate) fn strike(&mut self, any_valid: bool) -> bool {
        let Some(t) = self.turn.as_mut() else {
            return false;
        };
        t.strikes = match any_valid {
            true => 0,
            false => t.strikes + 1,
        };
        if t.strikes < STRIKES {
            return false;
        }
        let err = ErrorInfo::new(tool_errors::BAD_CALLS, BAD_CALLS);
        self.end_turn(TurnStop::Failed, Some(BAD_CALLS.into()), Some(err), None);
        true
    }
}
