// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Stopping: cancel and budget stops at every await point. A turn that a
//! restart interrupted is sealed in `seal.rs`.

use crate::machine::{Phase, Session};
use crate::steps::step_shell;
use crate::*;

const STOPPED: &str = "Stopped by the person.";

impl Session {
    /// Cancel or a budget stop: seal everything outstanding, close the turn.
    pub(crate) fn stop(&mut self, stop: TurnStop, budget: Option<BudgetHit>) {
        self.stop_with(stop, budget, None);
    }

    /// The host found a fault (a panic or a hang): seal the turn as failed,
    /// mark the session failed, and take no more input.
    pub(crate) fn fail_now(&mut self, err: ErrorInfo) {
        // Queued messages go first: closing the turn would otherwise claim
        // the next one and open a turn that nothing ever closes.
        self.inbox.clear();
        self.end_captures(err.clone());
        if self.turn.is_some() {
            self.stop_with(TurnStop::Failed, None, Some(err.clone()));
        }
        self.mark_failed(&err);
    }

    pub(crate) fn mark_failed(&mut self, err: &ErrorInfo) {
        self.turn = None;
        // Held notices go out before the session fails: a failed session
        // takes no more input, so nothing would write them later.
        self.write_notices();
        self.inbox.clear();
        self.out.retain(|o| {
            !matches!(
                o,
                Output::Request { .. } | Output::RunTool { .. } | Output::Idle
            )
        });
        self.emit(
            None,
            Event::SessionStatus(SessionStatus {
                mode: None,
                status: Status::Failed,
                reason: Some(err.message.clone()),
                calls: Vec::new(),
                deadline: None,
            }),
        );
        self.failed = true;
    }

    pub(crate) fn stop_with(
        &mut self,
        stop: TurnStop,
        budget: Option<BudgetHit>,
        error: Option<ErrorInfo>,
    ) {
        let Some(t) = self.turn.as_mut() else {
            self.out.push(Output::Refused(Refusal::NotRunning));
            return;
        };
        // A stop from outside ends the turn its own way, wrap-up or not.
        t.wrap_up = None;
        let post = t.closed;
        let reason = match (&budget, &error) {
            (Some(_), _) => Some("A budget ran out.".to_string()),
            (_, Some(e)) => Some(e.message.clone()),
            _ => Some(STOPPED.to_string()),
        };
        let outcome = match (&budget, &error) {
            (Some(_), _) => StepOutcome::Budget,
            (_, Some(_)) => StepOutcome::Failed,
            _ => StepOutcome::Cancelled,
        };
        // A retry waiting for its time has nothing in flight.
        let waited = t.waiting.take().is_some();
        match std::mem::replace(&mut t.phase, Phase::Between) {
            Phase::Between => {}
            Phase::Model(step) if waited => {
                if let Some(t) = self.turn.as_mut() {
                    t.phase = Phase::Model(step_shell(&step));
                }
                self.end_step(step.id.clone(), outcome, Some(step.usage));
            }
            Phase::Model(mut step) => {
                self.out.push(Output::CancelRequest(step.id.clone()));
                let id = step.id.clone();
                // What the cancelled request reported counts.
                let reported = step.reported.take();
                if let Some(u) = &reported {
                    step.usage = step.usage.plus(*u);
                    self.meter_attempt(u);
                }
                if step.purpose == Purpose::Reply && !step.blocks.is_empty() {
                    let continues = self.turn.as_mut().and_then(|t| t.continues.take());
                    self.emit(
                        Some(id.clone()),
                        Event::Assistant(Assistant {
                            content: step.blocks.clone(),
                            stop: StopReason::Cancelled,
                            stream: step.stream.clone(),
                            usage: None,
                            continues,
                        }),
                    );
                }
                self.emit(
                    Some(id.clone()),
                    Event::Attempt(Attempt {
                        outcome: AttemptOutcome::Cancelled,
                        error: None,
                        content: Vec::new(),
                        usage: reported,
                        retry: step.retry,
                        will_retry: false,
                    }),
                );
                if let Some(t) = self.turn.as_mut() {
                    t.phase = Phase::Model(step_shell(&step));
                }
                self.end_step(id, outcome, Some(step.usage));
            }
            Phase::Tools(calls) => self.cancel_calls(calls, outcome),
        }
        if post {
            self.turn = None;
            if error.is_none() {
                self.claim();
            }
            return;
        }
        self.end_turn(stop, reason, error, budget);
    }
}
