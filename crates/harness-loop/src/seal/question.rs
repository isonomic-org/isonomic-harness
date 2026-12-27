// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A turn a restart left waiting on the person's answer to a question is
//! kept open, not sealed: the question still waits, and its answer goes
//! on with the turn. That holds when the open step's every other call has
//! its result and nothing else in the session waits for a decision; any
//! other open turn is sealed as before.

use crate::machine::{Phase, Session, Turn};
use crate::tools::Calls;
use crate::*;
use harness_tools::QuestionSpec;

/// What the log says a waiting question's turn was doing.
struct Waiting {
    turn: TurnId,
    turn_started: Millis,
    steps: u32,
    step: StepId,
    step_started: Millis,
    calls: Vec<ToolCall>,
    call: CallId,
    question: Question,
}

/// The waiting question of the session's open turn, when that turn can go
/// on once it is answered.
fn waiting(own: &[&SessionEvent]) -> Option<Waiting> {
    let start = own
        .iter()
        .rposition(|e| matches!(e.event, Event::TurnStart(_)))?;
    let turn_events = &own[start..];
    if turn_events
        .iter()
        .any(|e| matches!(e.event, Event::TurnEnd(_)))
    {
        return None;
    }
    let turn = turn_events[0].turn.clone()?;
    let step_at = turn_events
        .iter()
        .rposition(|e| matches!(e.event, Event::StepStart(_)))?;
    let step_events = &turn_events[step_at..];
    let step = step_events[0].step.clone()?;
    let mut calls = Vec::new();
    let mut open: Vec<CallId> = Vec::new();
    let mut questions: Vec<Question> = Vec::new();
    let mut approvals = 0i32;
    for e in step_events {
        match &e.event {
            Event::StepEnd(_) => return None,
            Event::ToolCall(c) => {
                open.push(c.call.clone());
                calls.push(c.clone());
            }
            Event::ToolResult(r) => open.retain(|c| c != &r.call),
            Event::Question(q) => questions.push(q.clone()),
            Event::Answer(a) => questions.retain(|q| q.question != a.question),
            Event::ApprovalRequest(_) => approvals += 1,
            Event::ApprovalDecision(_) => approvals -= 1,
            _ => {}
        }
    }
    let [call] = open.as_slice() else { return None };
    let [question] = questions.as_slice() else {
        return None;
    };
    if approvals > 0 || question.call.as_ref() != Some(call) {
        return None;
    }
    let steps = turn_events
        .iter()
        .filter(|e| matches!(e.event, Event::StepStart(_)))
        .count() as u32;
    Some(Waiting {
        turn,
        turn_started: turn_events[0].at,
        steps,
        step,
        step_started: step_events[0].at,
        calls,
        call: call.clone(),
        question: question.clone(),
    })
}

impl Session {
    /// Keep the open turn waiting on its question, when the log allows
    /// it. True when it did; the turn is then not sealed.
    pub(crate) fn keep_waiting_question(&mut self) -> bool {
        let found = {
            let own: Vec<&SessionEvent> = self
                .events
                .iter()
                .filter(|e| e.session == self.id)
                .collect();
            waiting(&own)
        };
        let Some(w) = found else { return false };
        let spec = QuestionSpec {
            prompt: w.question.prompt.clone(),
            options: w.question.options.clone(),
            multiple: w.question.multiple,
            free_text: w.question.free_text,
        };
        let calls = Calls::waiting_on(
            (w.step, w.step_started),
            w.calls,
            (w.call, w.question.question, spec),
            self.now,
        );
        let mut turn = Turn::open(w.turn, w.turn_started, None);
        turn.steps = w.steps;
        turn.phase = Phase::Tools(calls);
        self.turn = Some(turn);
        true
    }

    /// The questions the session waits on.
    pub fn open_questions(&self) -> Vec<QuestionId> {
        let Some(Phase::Tools(c)) = self.turn.as_ref().map(|t| &t.phase) else {
            return Vec::new();
        };
        c.questions()
    }
}
