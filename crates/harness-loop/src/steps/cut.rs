// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Replies that cannot be used as they are: a reply cut at the output
//! limit while it held calls, whose calls are answered without running,
//! and an empty reply, asked for again once.

use crate::calls::Prepared;
use crate::machine::{Phase, Session, Step};
use crate::*;
use harness_core::kits::runtime::tool_errors;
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
        step.text_watch = Default::default();
        step.live.clear();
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
        let refused = ToolDone::error(runtime::errors::TOOL_CUT_OFF, runtime::CUT_CALL);
        self.refuse_calls(&step, &refused, true);
        let id = step.id.clone();
        self.end_step(id, StepOutcome::Complete, Some(step.usage));
        if self.strike(false) {
            return;
        }
        let Some(t) = self.turn.as_mut() else { return };
        t.cut_calls += 1;
        if t.cut_calls >= 2 {
            let err = ErrorInfo::new(runtime::errors::MODEL_OUTPUT_LIMIT, CUT_TWICE);
            return self.end_turn(TurnStop::Failed, Some(CUT_TWICE.into()), Some(err), None);
        }
        self.reply_step();
    }

    /// Records each call of `step` and answers it with `refused` at once.
    /// In a reply cut at the output limit, a call whose input text did not
    /// parse is answered as cut off before its input ended.
    pub(crate) fn refuse_calls(&mut self, step: &Step, refused: &ToolDone, reply_cut: bool) {
        for (p, _) in self.prepared(step, reply_cut) {
            let cut = match &p {
                Prepared::Answered { done, .. } if reply_cut => done
                    .error
                    .as_ref()
                    .is_some_and(|e| e.code == tool_errors::CUT)
                    .then(|| done.clone()),
                _ => None,
            };
            let rec = p.logged().clone();
            let call = rec.call.clone();
            self.emit(Some(step.id.clone()), Event::ToolCall(rec));
            let done = cut.unwrap_or_else(|| refused.clone());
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
            self.emit(Some(step.id.clone()), Event::ToolResult(result));
        }
    }
}

/// `blocks` with their answer text cut to its first `keep` bytes, later
/// blocks dropped, and `stream` cut to match.
fn cut_text(blocks: &mut Vec<Block>, stream: &mut Vec<Chunk>, keep: usize) {
    let mut left = keep;
    let mut kept = Vec::new();
    for b in blocks.drain(..) {
        if left == 0 {
            break;
        }
        match b {
            Block::Text { mut text } => {
                let mut end = left.min(text.len());
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.truncate(end);
                left -= end;
                kept.push(Block::Text { text });
            }
            other => kept.push(other),
        }
    }
    let lens: Vec<usize> = (kept.iter())
        .map(|b| match b {
            Block::Text { text } | Block::Reasoning { text, .. } => text.len(),
            _ => 0,
        })
        .collect();
    let mut used = vec![0usize; lens.len()];
    stream.retain_mut(|Chunk(block, len, _)| {
        let b = *block as usize;
        let room = lens.get(b).map_or(0, |l| l - used[b]);
        *len = (*len as usize).min(room) as u32;
        if let Some(u) = used.get_mut(b) {
            *u += *len as usize;
        }
        *len > 0
    });
    *blocks = kept;
}

impl Session {
    /// The reply step's answer text repeated itself while it streamed: the
    /// request is cancelled, the reply is written cut to its first `keep`
    /// bytes of answer, and the turn fails.
    pub(super) fn repeated_text(&mut self, keep: usize) {
        let Some(t) = self.turn.as_mut() else { return };
        let continues = t.continues.take();
        let Phase::Model(mut step) = std::mem::replace(&mut t.phase, Phase::Between) else {
            return;
        };
        self.out.push(Output::CancelRequest(step.id.clone()));
        if let Some(u) = step.reported.take() {
            step.usage = step.usage.plus(u);
            self.meter_attempt(&u);
        }
        cut_text(&mut step.blocks, &mut step.stream, keep);
        let id = step.id.clone();
        if let Some(t) = self.turn.as_mut() {
            t.phase = Phase::Model(super::step_shell(&step));
        }
        self.emit(
            Some(id.clone()),
            Event::Assistant(Assistant {
                content: step.blocks,
                stop: StopReason::Cancelled,
                stream: step.stream,
                usage: None,
                continues,
            }),
        );
        self.end_step(id, StepOutcome::Cancelled, Some(step.usage));
        let message = runtime::REPEATED_TEXT;
        let err = ErrorInfo::new(runtime::errors::LOOP_REPEATED_TEXT, message);
        self.end_turn(TurnStop::Failed, Some(message.into()), Some(err), None);
    }
}
