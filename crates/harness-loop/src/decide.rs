// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Approval decisions on tool calls, and the deadlines a tick checks: an
//! approval nobody answered, a client call nobody answered. One denial
//! ends the asking for its tool in the step.

use crate::machine::Session;
use crate::tools::{host, Call, State};
use crate::*;
use harness_tools::ToolDone;

/// What a denial is remembered by in a step: the tool, and the scope the
/// call resolved to when it has one.
pub(crate) type DenialKey = (String, Option<String>);

pub(crate) fn denial_key(call: &Call) -> DenialKey {
    let scope = call.access.as_ref().map(|a| a.scope.id.clone());
    (call.record.tool.clone(), scope)
}

/// The result of a call that was not asked because an earlier one was
/// turned down.
pub(crate) fn skipped(tool: &str, reason: &str) -> String {
    format!("An earlier call to {tool} in this step was not approved ({reason}), so this one was not asked.")
}

impl Session {
    pub(crate) fn decide(&mut self, id: CallId, d: ApprovalDecision) {
        // Only an approval still open is decided: one that a denial of its
        // tool closed earlier in the same tick is not decided again.
        let open = self
            .calls_mut()
            .and_then(|c| c.calls.get(&id))
            .is_some_and(|x| matches!(&x.state, State::Approval(a, _) if *a == d.approval));
        if !open {
            return;
        }
        let step = self.calls_mut().map(|c| c.step.clone());
        let (decision, basis) = (d.decision.clone(), d.basis.clone());
        let said = crate::guard::denied_text(d.reason.as_deref());
        // Every call the approval covers: one, or a batch.
        let members = self.members(&d.approval);
        let rule = self.approval_rule(&d.approval);
        let approval = d.approval.clone();
        self.emit(step, Event::ApprovalDecision(d));
        if decision == Decision::Allow {
            if members.len() > 1 {
                return self.allow_batch(&members, rule);
            }
            return self.run(id);
        }
        let reason = match basis {
            Basis::Ambiguous => "The answer was unclear, so this was not done.",
            Basis::Timeout => "No one approved this in time, so it was not done.",
            Basis::Cancelled => "The turn was stopped before this was approved.",
            _ => said.as_str(),
        };
        // The rest of a batch ends as its first call does, after it.
        let others: Vec<CallId> = members.into_iter().filter(|m| *m != id).collect();
        if basis == Basis::Cancelled {
            return self.deny_all(&id, &others, reason);
        }
        // One denial ends the asking for that tool, on that scope, in this
        // step: later calls are not asked, and open approvals for it close.
        let key = self
            .calls_mut()
            .and_then(|c| c.calls.get(&id))
            .map(denial_key);
        let Some(key) = key else {
            return self.deny_all(&id, &others, reason);
        };
        let open: Vec<(CallId, ApprovalId)> = self
            .calls_mut()
            .map(|c| {
                c.denied
                    .entry(key.clone())
                    .or_insert_with(|| reason.to_owned());
                c.driving = true;
                let same = c
                    .calls
                    .iter()
                    .filter(|(other, x)| **other != id && denial_key(x) == key);
                same.filter_map(|(other, x)| match &x.state {
                    State::Approval(a, _) if *a != approval => Some((other.clone(), a.clone())),
                    _ => None,
                })
                .collect()
            })
            .unwrap_or_default();
        self.finish(&id, ToolDone::denied(reason), false);
        for other in &others {
            self.finish(other, ToolDone::denied(reason), false);
        }
        // A batch is open under one approval for each call it covers: it
        // is decided once, and each of its calls ends.
        let mut closed: Vec<ApprovalId> = Vec::new();
        for (other, approval) in open {
            if closed.contains(&approval) {
                let said = skipped(&key.0, reason);
                self.finish(&other, ToolDone::denied(&said), false);
                continue;
            }
            // Ending the calls before it may have ended the turn, which
            // closed it.
            let waits = |x: &State| matches!(x, State::Approval(a, _) if *a == approval);
            let c = self.calls_mut();
            let Some(step) = c
                .filter(|c| c.calls.get(&other).is_some_and(|x| waits(&x.state)))
                .map(|c| c.step.clone())
            else {
                continue;
            };
            closed.push(approval.clone());
            let d = ApprovalDecision {
                remember: None,
                approval,
                decision: Decision::Deny,
                basis: Basis::Policy,
                by: host(),
                answer: None,
                reason: None,
            };
            self.emit(Some(step), Event::ApprovalDecision(d));
            let said = skipped(&key.0, reason);
            self.finish(&other, ToolDone::denied(&said), false);
        }
        if let Some(c) = self.calls_mut() {
            c.driving = false;
        }
        self.drive();
    }

    /// End `id`, then the rest of its batch, denied for `reason`.
    fn deny_all(&mut self, id: &CallId, others: &[CallId], reason: &str) {
        if let Some(c) = self.calls_mut() {
            c.driving = true;
        }
        self.finish(id, ToolDone::denied(reason), false);
        for other in others {
            self.finish(other, ToolDone::denied(reason), false);
        }
        if let Some(c) = self.calls_mut() {
            c.driving = false;
        }
        self.drive();
    }

    pub(crate) fn tick(&mut self) {
        let now = self.now;
        self.title_late();
        let expired: Vec<(CallId, ApprovalId)> = self
            .calls_mut()
            .map(|c| {
                c.calls
                    .iter()
                    .filter_map(|(id, x)| match &x.state {
                        State::Approval(a, Some(t)) if *t <= now => Some((id.clone(), a.clone())),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (id, approval) in expired {
            let d = ApprovalDecision {
                remember: None,
                approval,
                decision: Decision::Deny,
                basis: Basis::Timeout,
                by: host(),
                answer: None,
                reason: None,
            };
            self.decide(id, d);
        }
        let expired = self.client.expired(now);
        if !expired.is_empty() {
            self.settle_awaiting();
        }
        for (id, done) in expired {
            self.out.push(Output::CancelTool(id.clone()));
            self.finish(&id, done, false);
        }
    }
}
