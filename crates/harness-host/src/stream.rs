// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A model request's task: its stream feeds the loop until it ends, fails
//! or is cancelled. A cancel stops the task where it waits, even on a
//! stream that never yields again. Task handles the host keeps.

use crate::cancel::unless_cancelled;
use crate::connector_gate::calls_act;
use crate::exec::lock;
use crate::host::{Inner, Slot};
use crate::traits::*;
use harness_core::future::next;
use harness_core::*;
use harness_log::ModelEvent;
use harness_loop::Input as LoopInput;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;

impl Inner {
    pub(crate) fn start_model(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        step: StepId,
        request: harness_log::ModelRequest,
    ) {
        // A new step: its results share the step's bytes afresh.
        slot.step_bytes
            .store(0, std::sync::atomic::Ordering::SeqCst);
        let token = CancelToken::new();
        let gen = {
            // Under the lock `stop_work` takes the tokens with: a session
            // that failed starts no stream, and one that fails after this
            // finds the token and cancels it.
            let mut tokens = lock(&slot.tokens);
            if slot.failed.load(SeqCst) {
                return;
            }
            tokens.insert(step.clone(), token.clone());
            slot.gen.fetch_add(1, SeqCst) + 1
        };
        let hang = slot.inject_hang.swap(false, SeqCst);
        let (me, s, model) = (self.clone(), slot.clone(), self.deps.model.clone());
        // A request that has nothing more to deliver is no longer open: its
        // token goes, unless a retry already put its own under the step.
        let settle = |s: &Slot, step: &StepId, token: &CancelToken| {
            let mut tokens = lock(&s.tokens);
            if tokens.get(step).is_some_and(|t| t.same(token)) {
                tokens.remove(step);
            }
        };
        let task = async move {
            if hang {
                // Silent until cancelled, as a model that stopped answering.
                return token.cancelled().await;
            }
            // The memories' text goes to the model, never to the log.
            let request = match me.resolve_request(&s, request).await {
                Ok(r) => r,
                Err(error) => {
                    settle(&s, &step, &token);
                    if !token.is_cancelled() && s.gen.load(SeqCst) == gen {
                        me.apply(&s, LoopInput::ModelError { step, error }).await;
                    }
                    return;
                }
            };
            // The turn's view of the connections, taken at the reply's
            // first connector call, before the loop reads it.
            let mut viewed = false;
            let mut stream = model.stream(request, token.clone());
            while let Some(item) = unless_cancelled(&token, next(&mut stream)).await {
                let Some(item) = item else { break };
                if !viewed && item.as_ref().is_ok_and(calls_act) {
                    viewed = true;
                    unless_cancelled(&token, me.take_connections(&s, &step)).await;
                }
                if token.is_cancelled() || s.gen.load(SeqCst) != gen {
                    return;
                }
                let this = step.clone();
                let (input, last) = match item {
                    Ok(event) => {
                        let last = matches!(event, ModelEvent::Done { .. });
                        (LoopInput::Model { step: this, event }, last)
                    }
                    Err(error) => (LoopInput::ModelError { step: this, error }, true),
                };
                if last {
                    settle(&s, &step, &token);
                }
                me.apply(&s, input).await;
                if last {
                    return;
                }
            }
            settle(&s, &step, &token);
            if !token.is_cancelled() && s.gen.load(SeqCst) == gen {
                let mut error = ErrorInfo::new(
                    runtime::errors::MODEL_ENDED,
                    "The model stream ended early.",
                );
                error.transient = true;
                me.apply(&s, LoopInput::ModelError { step, error }).await;
            }
        };
        let h = self.deps.executor.run(slot.id.clone(), Box::pin(task));
        self.hold(h);
    }

    /// Keep a task's handle, and let go of those whose task finished. One
    /// that panicked stays until the watchdog reports its fault.
    pub(crate) fn hold(&self, h: RunHandle) {
        let mut st = lock(&self.state);
        st.handles.retain(|h| !h.finished() || h.fault().is_some());
        st.handles.push(h);
    }
}
