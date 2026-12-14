// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the loop reports beside its steps, kept for the shell: the last
//! step reports of each loaded session. Nothing of it is stored.

use crate::exec::lock;
use crate::host::{Host, Slot};
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_loop::{Report, StepReport};

/// Step reports kept per loaded session.
pub const STEP_REPORTS: usize = 64;

/// Takes one report of `slot`'s loop.
pub(crate) fn report(slot: &Slot, r: Report) {
    match r {
        Report::Step(s) => {
            let mut steps = lock(&slot.hub.steps);
            // The report of a finished reply takes the place of its
            // request's.
            if steps.back().is_some_and(|b| b.step == s.step) {
                steps.pop_back();
            }
            if steps.len() >= STEP_REPORTS {
                steps.pop_front();
            }
            steps.push_back(s);
        }
    }
}

impl Host {
    /// The step reports of a session, oldest first, at most the last
    /// [`STEP_REPORTS`]: how much of each reply or summary request the
    /// one before it already held, and what the model server reused.
    /// Loads the session when it is not loaded; a session just loaded has
    /// none. Shell only.
    pub fn step_reports(
        &self,
        caller: &Caller,
        id: &SessionId,
    ) -> BoxFuture<'_, Result<Vec<StepReport>, HostError>> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            if !matches!(caller.scope, Scope::Shell) {
                return Err(HostError::Unauthorized);
            }
            let slot = me.load(&caller, &id).await?;
            let steps = lock(&slot.hub.steps).iter().cloned().collect();
            Ok(steps)
        })
    }
}
