// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sealing a step's calls on cancel or a stop: every outstanding call
//! gets a cancelled result, and its approval or question is closed.

use super::{host, Calls, State};
use crate::machine::{Phase, Session};
use crate::*;
use harness_tools::ToolDone;

impl Session {
    /// Seal every outstanding call on cancel or a budget stop.
    pub(crate) fn cancel_calls(&mut self, mut calls: Calls, outcome: StepOutcome) {
        let step = calls.step.clone();
        let ids: Vec<CallId> = calls.calls.keys().cloned().collect();
        // An approval is decided once, whatever number of calls it covers:
        // one this step decided already is not decided again.
        let decided = |e: &SessionEvent| match &e.event {
            Event::ApprovalDecision(d) => Some(d.approval.clone()),
            _ => None,
        };
        let own = self.events.iter().rev();
        let mut closed: Vec<ApprovalId> = own
            .take_while(|e| !matches!(e.event, Event::StepStart(_)))
            .filter_map(decided)
            .collect();
        for id in ids {
            let Some(c) = calls.calls.get_mut(&id) else {
                continue;
            };
            match std::mem::replace(&mut c.state, State::Done) {
                State::Done => continue,
                State::Running => {
                    self.client.finish(&id);
                    self.out.push(Output::CancelTool(id.clone()));
                }
                State::Approval(approval, _) if closed.contains(&approval) => {}
                State::Approval(approval, _) => {
                    closed.push(approval.clone());
                    let d = ApprovalDecision {
                        remember: None,
                        approval,
                        decision: Decision::Deny,
                        basis: Basis::Cancelled,
                        by: host(),
                        answer: None,
                        reason: None,
                    };
                    self.emit(Some(step.clone()), Event::ApprovalDecision(d));
                }
                State::Question(question, _) => {
                    let a = Answer {
                        question,
                        selected: Vec::new(),
                        text: None,
                        skipped: true,
                        reason: None,
                        by: host(),
                    };
                    self.emit(Some(step.clone()), Event::Answer(a));
                }
                State::Waiting | State::Resolving => {}
            }
            let done = ToolDone::cancelled();
            self.emit(
                Some(step.clone()),
                Event::ToolResult(ToolResult {
                    call: id,
                    outcome: done.outcome,
                    content: done.content,
                    error: None,
                    truncated: None,
                    duration_ms: None,
                    display: None,
                    meta: None,
                }),
            );
        }
        // No call of a sealed step is open for the app any more.
        self.settle_awaiting();
        let usage = calls.usage;
        if let Some(t) = self.turn.as_mut() {
            t.phase = Phase::Tools(calls);
        }
        self.end_step(step, outcome, Some(usage));
    }
}
