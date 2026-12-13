// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Client results that come before their call is dispatched.
//!
//! A client call's `tool.call` event is in the log, where an app reads it,
//! from the moment the loop makes it. The host dispatches the call later:
//! in the same flush, or after an approval, a scope check or the calls
//! before it. A result that comes in between is held, a bounded number per
//! session, and handed to the loop when the call is dispatched. A result
//! for a call that is closed, or that the log never opened, is late.

use crate::exec::lock;
use crate::host::{Inner, Slot, State};
use crate::types::ClientOutcome;
use harness_core::*;
use harness_tools::{ToolDone, ToolOutput};
use std::sync::Arc;

/// The most results held for one session at a time: as many as one step
/// may have calls open, so an app answering honestly never meets it.
pub(crate) const HELD_MAX: usize = harness_loop::MAX_STEP_CALLS;

/// Whether the log shows `call` as a client call with no result yet:
/// looked for from the end of the loop's events back to the call itself.
pub(crate) fn logged_open(slot: &Slot, call: &CallId) -> bool {
    let lp = lock(&slot.lp);
    for e in lp.events().iter().rev() {
        match &e.event {
            Event::ToolResult(r) if &r.call == call => return false,
            Event::ToolCall(c) if &c.call == call => return c.kind == ToolKind::Client,
            _ => {}
        }
    }
    false
}

/// Hold `outcome` for `call` until it is dispatched. False when the
/// session already holds as many as it may, or one for this call.
pub(crate) fn hold(st: &mut State, s: &SessionId, call: &CallId, outcome: &ClientOutcome) -> bool {
    let key = (s.clone(), call.clone());
    let held = st.early.keys().filter(|(k, _)| k == s).count();
    if held >= HELD_MAX || st.early.contains_key(&key) {
        return false;
    }
    st.early.insert(key, outcome.clone());
    true
}

/// What the loop is given for an app's outcome.
pub(crate) fn done(outcome: ClientOutcome) -> ToolOutput {
    let (outcome, content, error) = match outcome {
        ClientOutcome::Ok(content) => (ToolOutcome::Ok, content, None),
        ClientOutcome::Error(err, content) => (ToolOutcome::Error, content, Some(err)),
    };
    // An app's result never records a memory change.
    ToolOutput::Done(ToolDone {
        meta: None,
        memory: Vec::new(),
        outcome,
        content,
        error,
        truncated: None,
        artifacts: Vec::new(),
    })
}

impl Inner {
    /// The call is dispatched: it is open for its result from now, and a
    /// result already held for it is given to the loop. True when one was.
    pub(crate) fn open_client_call(self: &Arc<Self>, slot: &Arc<Slot>, call: &CallId) -> bool {
        let held = {
            let mut st = lock(&self.state);
            st.client_calls.insert((slot.id.clone(), call.clone()));
            st.early.remove(&(slot.id.clone(), call.clone()))
        };
        let Some(outcome) = held else {
            return false;
        };
        let call = call.clone();
        let output = done(outcome);
        self.feed(slot, harness_loop::Input::Tool { call, output });
        true
    }
}
