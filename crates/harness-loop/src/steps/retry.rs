// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A failed model request: recorded as an attempt, then sent again while
//! the error is transient and retries are left, else the step fails.

use crate::machine::{Phase, Session};
use crate::*;

impl Session {
    /// `of`'s request failed; dropped when `of` is not the running step.
    pub(crate) fn model_error(&mut self, of: &StepId, err: ErrorInfo) {
        let max = self.cfg.max_retries;
        let Some(t) = self.turn.as_mut() else { return };
        let Phase::Model(step) = &mut t.phase else {
            return;
        };
        if &step.id != of {
            return;
        }
        let will_retry = err.transient && step.retry < max;
        let attempt = Attempt {
            outcome: AttemptOutcome::Error,
            error: Some(err.clone()),
            content: std::mem::take(&mut step.blocks),
            usage: None,
            retry: step.retry,
            will_retry,
        };
        let (id, purpose) = (step.id.clone(), step.purpose.clone());
        if will_retry {
            step.retry += 1;
            step.stream.clear();
            step.calls.clear();
            step.early.clear();
            step.refusal = None;
        }
        self.emit(Some(id.clone()), Event::Attempt(attempt));
        let mut err = err;
        if will_retry {
            // The same request again: the log has not changed for it.
            match self.step_request(&id) {
                Ok(request) => return self.out.push(Output::Request { step: id, request }),
                Err(e) => err = e,
            }
        }
        let usage = match self.turn.as_ref().map(|t| &t.phase) {
            Some(Phase::Model(s)) => Some(s.usage),
            _ => None,
        };
        self.end_step(id, StepOutcome::Failed, usage);
        self.after_failed_step(purpose, err);
    }
}
