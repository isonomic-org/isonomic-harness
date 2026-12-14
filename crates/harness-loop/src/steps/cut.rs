// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Replies that cannot be used as they are: a reply cut at the output
//! limit while it held calls, whose calls are answered without running,
//! and an empty reply, asked for again once.

use crate::machine::{Phase, Session, Step};
use crate::*;
use harness_tools::ToolDone;

/// Message of `model.empty`.
const EMPTY: &str = "The model sent an empty reply.";
/// Message of `model.output_limit`.
const CUT_TWICE: &str = "The model's reply was cut off twice before it finished a tool call.";

/// A reply with no text that is not white space, no call and no refusal,
/// whatever its stop. A reply that only reasoned is empty.
pub(super) fn is_empty(step: &Step) -> bool {
    let said = step.blocks.iter().any(|b| match b {
        Block::Text { text } => !text.trim().is_empty(),
        _ => false,
    });
    !said && step.calls.is_empty() && step.refusal.is_none()
}

impl Session {
    /// The first empty reply of a step: one attempt, and the same request
    /// at once. Its usage is metered now and counts in the step's.
    pub(super) fn empty_again(&mut self, mut step: Step, usage: Usage) {
        self.meter_reply(&step, &usage);
        let id = step.id.clone();
        let attempt = Attempt {
            outcome: AttemptOutcome::Error,
            error: Some(ErrorInfo::new(runtime::errors::MODEL_EMPTY, EMPTY)),
            content: std::mem::take(&mut step.blocks),
            usage: Some(usage),
            retry: step.retry,
            will_retry: true,
        };
        step.empties += 1;
        step.stream.clear();
        step.early.clear();
        let purpose = step.purpose.clone();
        if let Some(t) = self.turn.as_mut() {
            t.phase = Phase::Model(step);
        }
        self.emit(Some(id.clone()), Event::Attempt(attempt));
        match self.step_request(&id) {
            Ok(request) => self.send_request(id, &purpose, request),
            Err(err) => {
                let usage = match self.turn.as_ref().map(|t| &t.phase) {
                    Some(Phase::Model(s)) => Some(s.usage),
                    _ => None,
                };
                self.end_step(id, StepOutcome::Failed, usage);
                let reason = err.message.clone();
                self.end_turn(TurnStop::Failed, Some(reason), Some(err), None);
            }
        }
    }

    /// A reply step whose reply was cut at the output limit with calls:
    /// each call is recorded and answered at once, with no policy check,
    /// no approval and no run. The next reply step follows, unless this is
    /// the second such reply in a row.
    pub(super) fn cut_calls(&mut self, step: Step) {
        let (_, list) = self.call_records(&step);
        let id = step.id.clone();
        for rec in list {
            let call = rec.call.clone();
            self.emit(Some(id.clone()), Event::ToolCall(rec));
            let done = ToolDone::error(runtime::errors::TOOL_CUT_OFF, runtime::CUT_CALL);
            let result = ToolResult {
                call,
                outcome: done.outcome,
                content: done.content,
                error: done.error,
                truncated: None,
                duration_ms: None,
                display: None,
                meta: None,
            };
            self.emit(Some(id.clone()), Event::ToolResult(result));
        }
        self.end_step(id, StepOutcome::Complete, Some(step.usage));
        let Some(t) = self.turn.as_mut() else { return };
        t.cut_calls += 1;
        if t.cut_calls >= 2 {
            let err = ErrorInfo::new(runtime::errors::MODEL_OUTPUT_LIMIT, CUT_TWICE);
            return self.end_turn(TurnStop::Failed, Some(CUT_TWICE.into()), Some(err), None);
        }
        self.reply_step();
    }
}
