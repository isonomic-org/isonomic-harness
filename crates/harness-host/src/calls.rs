// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! An engine tool call's task. Each call runs against its own cancel
//! token: when the call is cancelled (the person or the turn cancels it, a
//! budget stops the turn, the session fails or shuts down) the task stops
//! where it waits, even on a tool that never returns, and its handle goes.
//! The loop records the cancelled result as it always has. A call still
//! running when the watchdog's hang time passes is given up with a
//! `tool.timeout` error, and the session goes on.
//!
//! A shell kit call is not dropped: it is asked to stop, and its own stop
//! ends the command, or the process the command became, before it ends.

use crate::cancel::{unless_cancelled, CancelToken};
use crate::deadline::{timed_out, Timing};
use crate::exec::{lock, CatchUnwind};
use crate::host::{Inner, Slot};
use crate::results::Limits;
use harness_core::*;
use harness_loop::Input as LoopInput;
use harness_tools::{Handler, ToolDone, ToolOutput};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;

/// An engine tool call still running.
pub(crate) struct Open {
    pub(crate) token: CancelToken,
    /// The call is of a kit that ends it when asked to stop (the shell
    /// kit): it is not dropped.
    pub(crate) stops_itself: bool,
    /// Its deadline, armed when it started to run.
    pub(crate) timing: Option<Timing>,
}

impl Inner {
    /// Run an engine tool call as a task of the session.
    pub(crate) fn run_engine(self: &Arc<Self>, slot: &Arc<Slot>, call: ToolCall, spec: ToolSpec) {
        let tool = match lock(&slot.registry)
            .get(&spec.name)
            .map(|e| e.handler.clone())
        {
            Some(Handler::Engine(t)) => t,
            _ => return,
        };
        if let Some(done) = self.recheck(slot, &call.call, &spec) {
            let output = crate::kits::refused(done);
            self.feed(
                slot,
                LoopInput::Tool {
                    call: call.call,
                    output,
                },
            );
            return;
        }
        let ctx = self.tool_ctx(slot, &call);
        let token = CancelToken::new();
        let stops_itself = self.stops_itself(tool.as_ref());
        let open = Open {
            token: token.clone(),
            stops_itself,
            timing: Timing::arm(&spec, tool.timeout_ms(&call.input, &ctx), self.now()),
        };
        {
            // Under the lock `stop_work` takes the calls with: a session
            // that failed starts no call, and one that fails after this
            // finds the call and stops it.
            let mut calls = lock(&slot.calls);
            if slot.failed.load(SeqCst) {
                return;
            }
            calls.insert(call.call.clone(), open);
        }
        let limits = Limits {
            kit: tool.kit().is_some(),
            keeps: tool.keeps(),
        };
        let page_tool = tool.kit().is_some_and(|m| m.kit == "browser");
        if page_tool {
            self.activity(slot, &call.call, &call.tool, None);
        }
        let (me, s) = (self.clone(), slot.clone());
        let task = async move {
            // A purge stops the run where it waits, and so does a cancel:
            // it writes no more, and has no result.
            let run = harness_tools::call_caught(tool.as_ref(), &call.input, &ctx);
            let run = CatchUnwind(Box::pin(run));
            let out = unless_cancelled(&token, s.tools.work(run)).await;
            let Some(Some(out)) = out else {
                // Stopped at its deadline: the timeout is its result.
                if let Some(output) = timed_out(&s, &call.call, &token) {
                    me.apply(
                        &s,
                        LoopInput::Tool {
                            call: call.call.clone(),
                            output,
                        },
                    )
                    .await;
                }
                settle(&s, &call.call, &token);
                return;
            };
            let output = match (timed_out(&s, &call.call, &token), out) {
                (Some(late), _) => late,
                // Answered already (given up at its time limit): the
                // tool's own answer is dropped, kept nowhere, and takes
                // none of the step's bytes.
                (None, _) if !still_open(&s, &call.call, &token) => return,
                (None, Ok(o)) => o,
                (None, Err(_)) => ToolOutput::Done(harness_tools::panicked(&call.tool)),
            };
            let output = me.fit_result(&s, &call.call, limits, output).await;
            if page_tool {
                let failed = matches!(&output, ToolOutput::Done(d) if d.error.is_some());
                let after = if failed { "failed" } else { "done" };
                me.activity(&s, &call.call, &call.tool, Some(after));
            }
            let input = LoopInput::Tool {
                call: call.call.clone(),
                output,
            };
            me.apply(&s, input).await;
            // Settled once the loop has the result: until then the call
            // still counts as running, so the watchdog never takes the
            // session for hung in between. A timeout that comes first is
            // refused by the loop, the call being answered.
            settle(&s, &call.call, &token);
        };
        let h = self.deps.executor.run(slot.id.clone(), Box::pin(task));
        self.hold(h);
    }

    /// The loop gave up a running call: a command it waits on is asked to
    /// stop, and the call's task stops.
    pub(crate) fn cancel_call(&self, slot: &Slot, call: &CallId) {
        let open = lock(&slot.calls).remove(call);
        match open {
            Some(open) => self.give_up(slot, call, open),
            // Not running here (over, or never an engine call): a command
            // the call started is still asked to stop.
            None => self.stop_in_kits(&slot.id, call),
        }
    }

    /// Stop every engine call the session has running.
    pub(crate) fn stop_calls(&self, slot: &Slot) {
        // Taken first: a kit asked to stop may end a call at once, and
        // a call that ends takes itself from the open calls.
        let running = std::mem::take(&mut *lock(&slot.calls));
        for (call, open) in running {
            self.give_up(slot, &call, open);
        }
    }

    /// The watchdog's hang time passed with engine calls running: each is
    /// stopped and answered with a timeout the model reads. False when no
    /// engine call was running.
    pub(crate) fn time_out_calls(self: &Arc<Self>, slot: &Arc<Slot>) -> bool {
        // A call with its own deadline is not hung before it: the deadline
        // answers it.
        let (running, timed): (Vec<_>, Vec<_>) = {
            let mut calls = lock(&slot.calls);
            let all = std::mem::take(&mut *calls);
            all.into_iter().partition(|(_, o)| o.timing.is_none())
        };
        let any = !running.is_empty() || !timed.is_empty();
        lock(&slot.calls).extend(timed);
        if !any {
            return false;
        }
        for (call, open) in running {
            self.give_up(slot, &call, open);
            let msg = "The tool did not answer in time and was stopped.";
            let output = ToolOutput::Done(ToolDone::error("tool.timeout", msg));
            self.feed(slot, LoopInput::Tool { call, output });
        }
        true
    }

    /// The kits are asked to stop the call. A shell call ends by itself;
    /// any other call's task stops where it waits. A shell backend that
    /// does not stop keeps the call's task, though the loop has its result
    /// already.
    fn give_up(&self, slot: &Slot, call: &CallId, open: Open) {
        self.stop_in_kits(&slot.id, call);
        if !open.stops_itself {
            open.token.cancel();
        }
    }
}

/// Whether `call` is still open under `token`.
fn still_open(slot: &Slot, call: &CallId, token: &CancelToken) -> bool {
    lock(&slot.calls)
        .get(call)
        .is_some_and(|o| o.token.same(token))
}

/// A call that is over is no longer running: it goes from the open calls,
/// unless the call is already open again under another token.
fn settle(slot: &Slot, call: &CallId, token: &CancelToken) {
    let mut calls = lock(&slot.calls);
    if calls.get(call).is_some_and(|o| o.token.same(token)) {
        calls.remove(call);
    }
}
