// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sealing a turn that a crash or restart left open: what asked the
//! person is closed, every call without a result gets one, and the step
//! and the turn end. No tool runs. The result says whether the call may
//! have taken effect, as far as the log can tell.

use crate::machine::{Session, Turn};
use crate::tools::host;
use crate::*;
use std::collections::BTreeMap;

mod question;

/// What the log asked the person about its calls.
#[derive(Default)]
struct Asked {
    /// Per call: the approval that gates it while it has no allow: `Some`
    /// undecided, `None` denied.
    approvals: BTreeMap<CallId, Option<ApprovalId>>,
    /// Per call: its question without an answer.
    questions: BTreeMap<CallId, QuestionId>,
}

impl Asked {
    fn note(&mut self, event: &Event) {
        match event {
            Event::ApprovalRequest(r) => {
                for call in r.call.iter().chain(&r.calls) {
                    self.approvals
                        .insert(call.clone(), Some(r.approval.clone()));
                }
            }
            Event::ApprovalDecision(d) if d.decision == Decision::Allow => {
                let open = |a: &Option<ApprovalId>| a.as_ref() != Some(&d.approval);
                self.approvals.retain(|_, a| open(a));
            }
            Event::ApprovalDecision(d) => {
                for a in self.approvals.values_mut() {
                    if a.as_ref() == Some(&d.approval) {
                        *a = None;
                    }
                }
            }
            Event::Question(q) => {
                if let Some(call) = &q.call {
                    self.questions.insert(call.clone(), q.question.clone());
                }
            }
            Event::Answer(a) => self.questions.retain(|_, q| *q != a.question),
            _ => {}
        }
    }

    /// Whether the call cannot have started: it waits for the person, or
    /// was denied.
    fn asked(&self, call: &CallId) -> bool {
        self.approvals.contains_key(call) || self.questions.contains_key(call)
    }
}

impl Session {
    /// Seal a turn left open by a crash or restart: `interrupted`, or
    /// `failed` with the error when a fault caused it.
    pub(crate) fn seal_interrupted(&mut self, error: Option<ErrorInfo>) {
        let mut open_turn = None;
        let mut open_step = None;
        let mut open_calls: Vec<CallId> = Vec::new();
        let mut open = Asked::default();
        for e in self.events.iter().filter(|e| e.session == self.id) {
            open.note(&e.event);
            match &e.event {
                Event::TurnStart(_) => open_turn = e.turn.clone(),
                Event::TurnEnd(_) => open_turn = None,
                Event::StepStart(_) => open_step = e.step.clone().zip(e.turn.clone()),
                Event::StepEnd(_) => open_step = None,
                Event::ToolCall(c) => open_calls.push(c.call.clone()),
                Event::ToolResult(r) => open_calls.retain(|c| c != &r.call),
                _ => {}
            }
        }
        let turn = open_turn.or_else(|| open_step.as_ref().map(|(_, t)| t.clone()));
        let Some(turn) = turn else { return };
        let closed = !self
            .events
            .iter()
            .any(|e| e.turn.as_ref() == Some(&turn) && matches!(e.event, Event::TurnStart(_)))
            || self
                .events
                .iter()
                .any(|e| e.turn.as_ref() == Some(&turn) && matches!(e.event, Event::TurnEnd(_)));
        let mine: Vec<SessionEvent> = self
            .events
            .iter()
            .filter(|e| e.turn.as_ref() == Some(&turn))
            .cloned()
            .collect();
        self.turn = Some(Turn {
            closed,
            breaker: harness_policy::breaker::Breaker::rebuild(&mine),
            ..Turn::open(turn, self.now, None)
        });
        let step = open_step.map(|(s, _)| s);
        for call in open_calls {
            // What asked the person about it is closed first, once for a
            // batch.
            let asked = open.asked(&call);
            if let Some(approval) = open.approvals.remove(&call).flatten() {
                for state in open.approvals.values_mut() {
                    if state.as_ref() == Some(&approval) {
                        *state = None;
                    }
                }
                let d = ApprovalDecision {
                    remember: None,
                    approval,
                    decision: Decision::Deny,
                    basis: Basis::Cancelled,
                    by: host(),
                    answer: None,
                    reason: None,
                };
                self.emit(step.clone(), Event::ApprovalDecision(d));
            }
            if let Some(question) = open.questions.remove(&call) {
                let a = Answer {
                    question,
                    selected: Vec::new(),
                    text: None,
                    skipped: true,
                    reason: None,
                    by: host(),
                };
                self.emit(step.clone(), Event::Answer(a));
            }
            let said = match asked {
                true => runtime::NOT_STARTED,
                false => runtime::OUTCOME_UNKNOWN,
            };
            let r = ToolResult {
                meta: None,
                call,
                outcome: ToolOutcome::Cancelled,
                content: vec![Block::text(said)],
                error: None,
                truncated: None,
                duration_ms: None,
                display: None,
            };
            self.emit(step.clone(), Event::ToolResult(r));
        }
        if let Some(s) = step {
            // What the reply had saved is kept, cut off.
            if let Some(reply) = self.saved_reply(&s) {
                self.emit(Some(s.clone()), Event::Assistant(reply));
            }
            self.emit(
                Some(s.clone()),
                Event::Attempt(Attempt {
                    outcome: AttemptOutcome::Cancelled,
                    error: None,
                    content: Vec::new(),
                    usage: None,
                    retry: 0,
                    will_retry: false,
                }),
            );
            self.end_step(s, StepOutcome::Cancelled, None);
        }
        if closed {
            self.turn = None;
            return;
        }
        let (stop, reason) = match &error {
            Some(e) => (TurnStop::Failed, e.message.clone()),
            None => (
                TurnStop::Interrupted,
                "The session restarted during this turn.".to_string(),
            ),
        };
        self.end_turn(stop, Some(reason), error, None);
        // Recovery never starts new work by itself.
        self.out.retain(|o| !matches!(o, Output::Request { .. }));
        if let Some(t) = &self.turn {
            if t.closed {
                self.turn = None;
            }
        }
    }
}
