// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A failed model request: recorded as an attempt, then sent again after
//! a wait while the error is transient and retries are left, else the step
//! fails. A request the model server found too long makes room and asks
//! again in a new step. The loop keeps no clock: a wait is an `Output::Wake` the host
//! turns into a timer, and the request goes at the first input at or after
//! its time.

use crate::machine::{Phase, Session, Waiting};
use crate::*;
use runtime::{RETRY_WAIT_FIRST_MS, RETRY_WAIT_MAX_MS};

/// The message of a turn that overflowed the context three times, or
/// once with the window unknown.
pub(crate) const OVERFLOW_STOP: &str = "The conversation is too long for the model, and making room did not help. Start a new conversation or ask for a shorter answer.";

/// The most retries of a request that timed out: the model server or the
/// hang watch already waited for it, so it is sent again only as the
/// step's first retry, and a model that says nothing ends the turn after
/// two waits instead of three.
const TIMEOUT_RETRIES: u32 = 1;

/// The most retries `err` may have, of the session's `max`.
fn retries_for(err: &ErrorInfo, max: u32) -> u32 {
    if err.code == runtime::errors::MODEL_TIMEOUT {
        max.min(TIMEOUT_RETRIES)
    } else {
        max
    }
}

/// The wait before retry number `n` (from 1): doubling from the first
/// wait, capped; the server's own wait when it named one. `None` when the
/// server asked for more than the cap, which ends retrying.
pub(crate) fn retry_wait(n: u32, err: &ErrorInfo) -> Option<u64> {
    match err.retry_after_ms {
        Some(ms) => (ms <= RETRY_WAIT_MAX_MS).then_some(ms),
        None => {
            let doubled = RETRY_WAIT_FIRST_MS.saturating_mul(1 << n.saturating_sub(1).min(16));
            Some(doubled.min(RETRY_WAIT_MAX_MS))
        }
    }
}

impl Session {
    /// `of`'s request failed; dropped when `of` is not the running step,
    /// or when the step waits for a retry and nothing is in flight.
    pub(crate) fn model_error(&mut self, of: &StepId, err: ErrorInfo) {
        let max = retries_for(&err, self.cfg.max_retries);
        let Some(t) = self.turn.as_mut() else { return };
        let Phase::Model(step) = &mut t.phase else {
            return;
        };
        if &step.id != of || t.waiting.is_some() {
            return;
        }
        if err.code == runtime::errors::CONTEXT_OVERFLOW && step.purpose == Purpose::Reply {
            return self.overflowed(err);
        }
        let retries = err.transient && step.purpose != Purpose::Title && step.retry < max;
        let wait = retries.then(|| retry_wait(step.retry + 1, &err)).flatten();
        let will_retry = wait.is_some();
        let reported = step.reported.take();
        step.usage = step.usage.plus(reported.unwrap_or_default());
        let attempt = Attempt {
            outcome: AttemptOutcome::Error,
            error: Some(err.clone()),
            content: std::mem::take(&mut step.blocks),
            usage: reported,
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
            step.text_watch = Default::default();
            step.texted.clear();
            step.live.clear();
        }
        if let Some(u) = &reported {
            self.meter_attempt(u);
        }
        self.emit(Some(id.clone()), Event::Attempt(attempt));
        match wait {
            Some(0) => self.resend(id, purpose),
            Some(ms) => {
                let until = self.now + ms;
                if let Some(t) = self.turn.as_mut() {
                    t.waiting = Some(Waiting { step: id, until });
                }
                self.out.push(Output::Wake { at: until });
            }
            None => self.fail_open_step(id, purpose, err),
        }
    }

    /// The model server found the reply step's request longer than its
    /// context. The attempt and a failed `step.end` are written; then,
    /// with the window known and fewer than two overflows in this run of
    /// steps, the reply step plans again on the shrunk window down to its
    /// low-water mark and a new step asks. Otherwise the turn ends.
    fn overflowed(&mut self, err: ErrorInfo) {
        let known = self.cfg.window_tokens().is_some();
        let Some(t) = self.turn.as_mut() else { return };
        let Phase::Model(step) = &mut t.phase else {
            return;
        };
        let again = known && t.overflow_retries < 2;
        let reported = step.reported.take();
        step.usage = step.usage.plus(reported.unwrap_or_default());
        let attempt = Attempt {
            outcome: AttemptOutcome::Error,
            error: Some(err),
            content: std::mem::take(&mut step.blocks),
            usage: reported,
            retry: step.retry,
            will_retry: again,
        };
        let id = step.id.clone();
        if let Some(u) = &reported {
            self.meter_attempt(u);
        }
        self.emit(Some(id.clone()), Event::Attempt(attempt));
        if !again {
            let err = ErrorInfo::new(runtime::errors::CONTEXT_OVERFLOW, OVERFLOW_STOP);
            return self.fail_open_step(id, Purpose::Reply, err);
        }
        let usage = match self.turn.as_ref().map(|t| &t.phase) {
            Some(Phase::Model(s)) => Some(s.usage),
            _ => None,
        };
        self.end_step(id, StepOutcome::Failed, usage);
        if let Some(t) = self.turn.as_mut() {
            t.overflow_retries += 1;
            t.recover = true;
        }
        self.reply_step();
    }

    /// A waiting retry whose time has come sends its request.
    pub(crate) fn wake_retry(&mut self) {
        let Some(t) = self.turn.as_mut() else { return };
        if t.waiting.as_ref().is_none_or(|w| w.until > self.now) {
            return;
        }
        let Some(w) = t.waiting.take() else { return };
        let Phase::Model(step) = &t.phase else { return };
        let purpose = step.purpose.clone();
        self.resend(w.step, purpose);
    }

    /// The same request again: the log has not changed for it.
    fn resend(&mut self, id: StepId, purpose: Purpose) {
        match self.step_request(&id) {
            Ok(request) => self.send_request(id, &purpose, request),
            Err(e) => self.fail_open_step(id, purpose, e),
        }
    }

    /// The running step ends failed with `err`.
    fn fail_open_step(&mut self, id: StepId, purpose: Purpose, err: ErrorInfo) {
        let usage = match self.turn.as_ref().map(|t| &t.phase) {
            Some(Phase::Model(s)) => Some(s.usage),
            _ => None,
        };
        self.end_step(id, StepOutcome::Failed, usage);
        self.after_failed_step(purpose, err);
    }
}
