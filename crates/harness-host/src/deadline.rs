// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Per-call deadlines (`docs/tools.md`): armed when an engine call starts
//! to run, so a wait for an approval or a batch slot does not count. At
//! the deadline the call's kit is asked to stop and its token cancelled;
//! once it settles, or a short grace has passed, one result with outcome
//! timeout is recorded, and a later answer of the tool is dropped. A
//! cancel that comes first wins: the call is no longer running.

use crate::exec::lock;
use crate::host::{Inner, Slot};
use harness_core::*;
use harness_loop::Input as LoopInput;
use harness_tools::deadline::{deadline_for, timeout_text, GRACE_MS};
use harness_tools::{ToolDone, ToolOutput};
use std::future::Future;
use std::sync::Arc;
use std::task::Poll;

/// A running call's deadline.
#[derive(Clone, Debug)]
pub(crate) struct Timing {
    /// When it is due.
    pub at: Millis,
    /// The deadline, for the text.
    pub ms: u64,
    /// The tool's spec, for the text.
    pub spec: ToolSpec,
    /// Past the deadline: the call was stopped, and gets its timeout by
    /// this time at the latest.
    pub grace: Option<Millis>,
}

impl Timing {
    /// The deadline of a call of `spec` that starts now, if it has one.
    pub(crate) fn arm(spec: &ToolSpec, own: Option<u64>, now: Millis) -> Option<Self> {
        let ms = deadline_for(spec, own)?;
        Some(Timing {
            at: now + ms,
            ms,
            spec: spec.clone(),
            grace: None,
        })
    }

    /// The timeout result.
    pub(crate) fn result(&self) -> ToolOutput {
        ToolOutput::Done(ToolDone::timeout(&timeout_text(&self.spec, self.ms)))
    }
}

impl Inner {
    /// `fut`, or `None` after `ms` of the host's clock.
    pub(crate) async fn within<F: Future>(&self, ms: u64, fut: F) -> Option<F::Output> {
        let mut sleep = self.deps.spawner.sleep(ms);
        let mut fut = std::pin::pin!(fut);
        std::future::poll_fn(move |cx| match fut.as_mut().poll(cx) {
            Poll::Ready(v) => Poll::Ready(Some(v)),
            Poll::Pending => sleep.as_mut().poll(cx).map(|()| None),
        })
        .await
    }

    /// Calls whose deadline passed are stopped; those whose grace passed
    /// too are answered with their timeout.
    pub(crate) fn tick_deadlines(self: &Arc<Self>, slot: &Arc<Slot>, now: Millis) {
        let mut due = Vec::new();
        let mut late = Vec::new();
        {
            let mut calls = lock(&slot.calls);
            for (id, open) in calls.iter_mut() {
                let Some(t) = open.timing.as_mut() else {
                    continue;
                };
                match t.grace {
                    None if now >= t.at => {
                        t.grace = Some(now + GRACE_MS);
                        due.push((id.clone(), open.token.clone(), open.stops_itself));
                    }
                    Some(g) if now >= g => late.push(id.clone()),
                    _ => {}
                }
            }
        }
        for id in late {
            let timing = lock(&slot.calls).remove(&id).and_then(|o| o.timing);
            if let Some(t) = timing {
                let output = t.result();
                self.feed(slot, LoopInput::Tool { call: id, output });
            }
        }
        for (id, token, stops_itself) in due {
            self.stop_in_kits(&slot.id, &id);
            if !stops_itself {
                token.cancel();
            }
        }
    }
}

/// The timeout of a call that was stopped at its deadline, taken from
/// the open calls: what the call's task records in place of its own end.
pub(crate) fn timed_out(
    slot: &Slot,
    call: &CallId,
    token: &crate::cancel::CancelToken,
) -> Option<ToolOutput> {
    let mut calls = lock(&slot.calls);
    let open = calls.get(call).filter(|o| o.token.same(token))?;
    open.timing.as_ref()?.grace?;
    calls
        .remove(call)
        .and_then(|o| o.timing)
        .map(|t| t.result())
}
