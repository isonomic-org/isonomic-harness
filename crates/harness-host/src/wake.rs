// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the loop asks of the host beside its events: a wake, turned into
//! a timer that ticks the loop at its time, and the reports of its steps,
//! the last of each loaded session kept for the shell. Nothing of it is
//! stored.

use crate::exec::lock;
use crate::host::{Host, Inner, Slot};
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_loop::{Input as LoopInput, Report, StepReport};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;

/// Step reports kept per loaded session.
pub const STEP_REPORTS: usize = 64;

/// The loop of `slot` asked to be called again at `at` (a retry that
/// waits): a timer by the spawner's sleep, then a tick. Meanwhile the
/// watchdog ticks the session as one waiting for a person. A session that
/// failed or was unloaded meanwhile is not ticked; a tick that comes for a
/// wake the loop no longer waits for does nothing.
pub(crate) fn wake(inner: &Arc<Inner>, slot: &Arc<Slot>, at: Millis) {
    // Until then the watchdog counts the session as waiting, not hung.
    lock(&inner.state).wakes.insert(slot.id.clone(), at);
    let wait = at.saturating_sub(inner.now());
    let sleep = inner.deps.spawner.sleep(wait);
    let (me, s) = (inner.clone(), slot.clone());
    inner.deps.spawner.spawn(Box::pin(async move {
        sleep.await;
        {
            let mut st = lock(&me.state);
            if st.wakes.get(&s.id) == Some(&at) {
                st.wakes.remove(&s.id);
            }
        }
        let current = me.slot(&s.id).is_some_and(|c| Arc::ptr_eq(&c, &s));
        if current && !s.failed.load(SeqCst) {
            me.apply(&s, LoopInput::Tick).await;
        }
    }));
}

/// Takes one report of `slot`'s loop. `after`: the seq of the event it
/// follows, when that is not published yet.
pub(crate) fn report(slot: &Slot, r: Report, after: Option<Seq>) {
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
        Report::Context(c) => slot.hub.context(c, after),
        // The caller of `compact_session` reads it from the outputs.
        Report::CompactAccepted { .. } => {}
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
