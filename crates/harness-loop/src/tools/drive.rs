// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Driving a step's calls: batches one after another, and each call
//! dispatched through its checks, policy and approval.

use super::State;
use crate::machine::Session;
use crate::*;
use harness_core::kits::runtime::tool_errors;
use harness_tools::{guard, with_fields, ToolDone};

/// The text of `tool.repeat`.
pub(crate) const REPEAT_REFUSED: &str =
    "This exact call was made 5 times in a row. It was not run again.";

impl Session {
    /// Dispatch batches, one after another, for as long as the one before
    /// has every result; then end the step and start the next. A loop: a
    /// call that ends as it is dispatched (refused, denied, shown) reports
    /// back here without starting the next batch from inside this one.
    pub(crate) fn drive(&mut self) {
        loop {
            let Some(c) = self.calls_mut() else { return };
            let last = c.next.checked_sub(1).and_then(|n| c.batches.get(n));
            let open = last.is_some_and(|b| {
                b.iter()
                    .any(|id| c.calls.get(id).is_some_and(|x| x.state != State::Done))
            });
            if c.driving {
                return;
            }
            if open {
                return self.fill_batch();
            }
            if c.next >= c.batches.len() {
                let (step, usage) = (c.step.clone(), c.usage);
                let valid = c.calls.values().any(|x| x.valid);
                self.end_step(step, StepOutcome::ToolCalls, Some(usage));
                if self.strike(valid) {
                    return;
                }
                return self.reply_step();
            }
            c.next += 1;
            c.driving = true;
            self.start_calls();
            if let Some(c) = self.calls_mut() {
                c.driving = false;
            }
        }
    }

    /// The current batch is open: start its waiting calls while slots are
    /// free. A batch ends only once every call has its result.
    fn fill_batch(&mut self) {
        let Some(c) = self.calls_mut() else { return };
        c.driving = true;
        self.start_calls();
        if let Some(c) = self.calls_mut() {
            c.driving = false;
        }
        // A call that ended as it started may have closed the batch.
        let done = self.calls_mut().is_some_and(|c| {
            c.current()
                .iter()
                .all(|id| c.calls.get(id).is_none_or(|x| x.state == State::Done))
        });
        if done {
            self.drive();
        }
    }

    /// Dispatch the current batch's waiting calls, in model order, while
    /// fewer than the width run at once. Policy is judged as each starts.
    fn start_calls(&mut self) {
        let width = self.cfg.width.max(1);
        let batch = self.calls_mut().map(|c| c.current()).unwrap_or_default();
        for id in batch {
            let Some(c) = self.calls_mut() else { return };
            let running = c
                .calls
                .values()
                .filter(|x| x.state == State::Running)
                .count();
            let waiting = c.calls.get(&id).is_some_and(|x| x.state == State::Waiting);
            if !waiting {
                continue;
            }
            if running >= width {
                return;
            }
            self.dispatch(id);
        }
    }

    pub(super) fn dispatch(&mut self, id: CallId) {
        let policy = self.cfg.preset.policy.clone();
        let flags = self.flags;
        let Some(c) = self.calls_mut() else { return };
        let Some(call) = c.calls.get(&id) else { return };
        // A call a batch approval covers is already asked, or decided.
        if call.state != State::Waiting {
            return;
        }
        let (rec, allowed) = (call.record.clone(), call.allowed.clone());
        if call.over {
            let most = self.step_calls();
            let msg = format!(
                "Only the first {most} tool calls of a step run. Make this call again, \
                 or fewer calls at a time."
            );
            return self.refused(&id, ToolDone::error(runtime::errors::TOOL_TOO_MANY, &msg));
        }
        let forwarded = call.notes.forwarded.is_some();
        if let Some(done) = call.answer.clone() {
            return self.finish(&id, done, false);
        }
        let Some(spec) = call.spec.clone() else {
            let msg = format!("There is no tool named {}.", rec.tool);
            return self.finish(&id, ToolDone::error("tool.unknown", &msg), false);
        };
        if spec.kind == ToolKind::Display {
            return self.display_call(&id, &rec);
        }
        if spec.name == crate::widgets::FIND_WIDGET && spec.kind == ToolKind::Engine {
            return self.find_widget_call(&id, &rec);
        }
        if crate::ask::is_ask(&spec) {
            if let Some(refused) = self.ask_refusal(&rec) {
                return self.finish(&id, refused, false);
            }
        }
        if let Err(g) = guard(&spec, &rec.input, rec.input_raw.as_deref()) {
            let g = match forwarded {
                true => with_fields(g, &spec),
                false => g,
            };
            return self.refused(&id, ToolDone::error("tool.input", &g.message));
        }
        if self.repeats_too_often(&rec) {
            let done = ToolDone::error(tool_errors::REPEAT, REPEAT_REFUSED);
            return self.refused(&id, done);
        }
        if spec.scope.is_some() {
            return self.resolve(id, rec, spec);
        }
        if let Some(rule) = allowed {
            return self.go_ahead(id, &rec, &spec, rule);
        }
        let verdict = match self.memory_verdict(&spec, &rec) {
            Some(Err(refused)) => return self.finish(&id, refused, false),
            Some(Ok(verdict)) => verdict,
            None => policy.policy.evaluate(&spec, &flags),
        };
        self.judged(id, &rec, &spec, verdict);
    }

    /// Answer a call refused before it ran: it is no valid call.
    fn refused(&mut self, id: &CallId, done: ToolDone) {
        if let Some(call) = self.calls_mut().and_then(|c| c.calls.get_mut(id)) {
            call.valid = false;
        }
        self.finish(id, done, false);
    }

    /// Whether the turn's last four results are of this very call, with
    /// one result: a fifth would not help.
    fn repeats_too_often(&self, rec: &ToolCall) -> bool {
        let sig = crate::repeat::call_signature(rec);
        self.turn.as_ref().is_some_and(|t| t.repeats.refuses(sig))
    }
}
