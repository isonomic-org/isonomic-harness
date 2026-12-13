// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Batch approvals: for an app that draws them (`Components::batch`), one
//! approval covers a call and the calls right after it in the step to the
//! same tool that policy would ask about under the same rule. The calls
//! still run one by one in the step's order; each is judged again just
//! before it runs, and goes ahead without asking only if policy would ask
//! under that same rule or would not ask at all (`docs/components.md`).
//!
//! Only tools with no scope are batched: a kit call resolves what it
//! touches against the files as they are when it runs, so its approval is
//! never made ahead of the calls before it. Nor are memory changes: each
//! is checked against the memory written before it (`memory_verdict`).

use crate::machine::Session;
use crate::tools::State;
use crate::*;
use harness_policy::memory::changes;
use harness_policy::Verdict;
use harness_tools::guard;

/// The most calls one batch approval covers.
pub const BATCH_MAX: usize = 16;

impl Session {
    /// Whether the app draws batch approvals.
    fn batches_drawn(&self) -> bool {
        self.cfg.components.as_ref().is_some_and(|c| c.batch)
    }

    /// The calls a batch approval for `id` covers besides it: those right
    /// after it in the step, to the same tool, still waiting, within the
    /// step's limit, whose input passes the guard and that policy asks
    /// about under `rule`. Empty when the app does not draw batches, the
    /// tool has a scope or it changes memory.
    pub(crate) fn batch_followers(
        &mut self,
        id: &CallId,
        spec: &ToolSpec,
        rule: &ApprovalRule,
    ) -> Vec<CallId> {
        let memory = spec.kind == ToolKind::Engine && changes(&spec.name);
        if !self.batches_drawn() || spec.scope.is_some() || memory {
            return Vec::new();
        }
        let policy = self.cfg.preset.policy.policy.clone();
        let flags = self.flags;
        let Some(c) = self.calls_mut() else {
            return Vec::new();
        };
        let order = c.order();
        let Some(at) = order.iter().position(|x| x == id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for next in &order[at + 1..] {
            let Some(x) = c.calls.get(next) else { break };
            let same = x.spec.as_ref().is_some_and(|s| s.name == spec.name);
            let fits = same
                && x.state == State::Waiting
                && !x.over
                && x.allowed.is_none()
                && guard(spec, &x.record.input, x.record.input_raw.as_deref()).is_ok()
                && policy.evaluate(spec, &flags) == Verdict::Ask(rule.clone());
            if !fits || out.len() + 1 >= BATCH_MAX {
                break;
            }
            out.push(next.clone());
        }
        out
    }

    /// The rule an approval of this session was asked under.
    pub(crate) fn approval_rule(&self, approval: &ApprovalId) -> Option<ApprovalRule> {
        self.events.iter().rev().find_map(|e| match &e.event {
            Event::ApprovalRequest(r) if &r.approval == approval => Some(r.rule.clone()),
            _ => None,
        })
    }

    /// The calls an approval covers, in the step's order.
    pub(crate) fn members(&mut self, approval: &ApprovalId) -> Vec<CallId> {
        let Some(c) = self.calls_mut() else {
            return Vec::new();
        };
        let order = c.order();
        order
            .into_iter()
            .filter(|id| {
                c.calls
                    .get(id)
                    .is_some_and(|x| matches!(&x.state, State::Approval(a, _) if a == approval))
            })
            .collect()
    }

    /// A batch was allowed: the calls of the batch being dispatched run
    /// now, the others when their turn comes.
    pub(crate) fn allow_batch(&mut self, members: &[CallId], rule: Option<ApprovalRule>) {
        let mut now = Vec::new();
        if let Some(c) = self.calls_mut() {
            let current = c.current();
            for id in members {
                let Some(x) = c.calls.get_mut(id) else {
                    continue;
                };
                if current.contains(id) {
                    now.push(id.clone());
                } else {
                    x.state = State::Waiting;
                    x.allowed = rule.clone();
                }
            }
            c.driving = true;
        }
        for id in now {
            self.run(id);
        }
        if let Some(c) = self.calls_mut() {
            c.driving = false;
        }
        self.drive();
    }

    /// A call a batch approval covered, now dispatched: judged again, it
    /// runs if policy asks under the batch's rule or does not ask.
    pub(crate) fn go_ahead(
        &mut self,
        id: CallId,
        rec: &ToolCall,
        spec: &ToolSpec,
        rule: ApprovalRule,
    ) {
        let policy = self.cfg.preset.policy.policy.clone();
        let verdict = policy.evaluate(spec, &self.flags);
        if let Some(x) = self.calls_mut().and_then(|c| c.calls.get_mut(&id)) {
            x.allowed = None;
        }
        match verdict {
            Verdict::Ask(r) if r == rule => self.run(id),
            v => self.judged(id, rec, spec, v),
        }
    }
}
