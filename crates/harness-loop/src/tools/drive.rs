// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Driving a step's calls: batches one after another, and each call
//! dispatched through its checks, policy and approval.

use super::State;
use crate::machine::Session;
use crate::*;
use harness_tools::{guard, ToolDone};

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
            if c.driving || open {
                return;
            }
            if c.next >= c.batches.len() {
                let (step, usage) = (c.step.clone(), c.usage);
                self.end_step(step, StepOutcome::ToolCalls, Some(usage));
                return self.reply_step();
            }
            let batch = c.batches[c.next].clone();
            c.next += 1;
            c.driving = true;
            for id in batch {
                self.dispatch(id);
            }
            if let Some(c) = self.calls_mut() {
                c.driving = false;
            }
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
            return self.finish(
                &id,
                ToolDone::error(runtime::errors::TOOL_TOO_MANY, &msg),
                false,
            );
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
            return self.finish(&id, ToolDone::error("tool.input", &g.message), false);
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
}
