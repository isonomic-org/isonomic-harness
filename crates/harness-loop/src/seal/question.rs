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
    /// The turn's steps as its step limit counts them.
    steps: u32,
    /// Whether the turn has made a summary step.
    summarized: bool,
    /// What the turn and its open step have used so far, as recorded. A
    /// reply that reported no usage was metered on an estimate the log
    /// does not keep; after a restart it counts as nothing.
    usage: (Usage, Usage),
    step: StepId,
    step_started: Millis,
    calls: Vec<ToolCall>,
    call: CallId,
    question: Question,
}

/// What an event says was used: an attempt's or a reply's usage.
fn used(e: &SessionEvent) -> Usage {
    let u = match &e.event {
        Event::Attempt(a) => a.usage,
        Event::Assistant(a) => a.usage,
        _ => None,
    };
    u.unwrap_or_default()
}

/// The turn's steps as the step limit counts them: reply steps, but not
/// the one that asks again after the model server found the context too
/// long (`Turn::free_step`).
fn counted_steps(turn_events: &[&SessionEvent]) -> (u32, bool) {
    let (mut steps, mut summarized, mut free) = (0, false, false);
    for e in turn_events {
        match &e.event {
            // A continue opens its turn as summarised (`Turn::open`).
            Event::TurnStart(t) => summarized |= t.cause == Cause::Continue,
            Event::StepStart(s) if s.purpose == Purpose::Summary => summarized = true,
            Event::StepStart(s) if s.purpose == Purpose::Reply => {
                if !std::mem::take(&mut free) {
                    steps += 1;
                }
            }
            Event::Attempt(a) => {
                // Owed until the next reply step, whatever attempts come
                // between (a summary step's retry, say).
                let code = a.error.as_ref().map(|e| e.code.as_str());
                if code == Some(runtime::errors::CONTEXT_OVERFLOW) && a.will_retry {
                    free = true;
                }
            }
            _ => {}
        }
    }
    (steps, summarized)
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
            _ => {}
        }
    }
    let [call] = open.as_slice() else { return None };
    let [question] = questions.as_slice() else {
        return None;
    };
    // A call waiting on an approval has no result either, so the one
    // open call being the asked one leaves no approval open.
    if question.call.as_ref() != Some(call) {
        return None;
    }
    let (steps, summarized) = counted_steps(turn_events);
    let sum = |es: &[&SessionEvent]| es.iter().fold(Usage::default(), |u, e| u.plus(used(e)));
    Some(Waiting {
        turn,
        turn_started: turn_events[0].at,
        steps,
        summarized,
        usage: (sum(turn_events), sum(step_events)),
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
        let (turn_usage, step_usage) = w.usage;
        let calls = Calls::waiting_on(
            (w.step, w.step_started, step_usage),
            w.calls,
            (w.call, w.question.question, spec),
            self.now,
        );
        let mut turn = Turn::open(w.turn.clone(), w.turn_started, None);
        turn.steps = w.steps;
        turn.summarized = w.summarized;
        turn.usage = turn_usage;
        turn.meter.add(&turn_usage);
        for _ in 0..w.steps {
            turn.meter.step();
        }
        let sig = |c: &ToolCall| self.run_signature(c);
        turn.repeats = crate::repeat::Record::from_log_by(&self.events, &w.turn, sig);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn event(event: Event) -> SessionEvent {
        SessionEvent {
            session: SessionId::from("ses_0001"),
            seq: 1,
            at: 0,
            turn: Some(TurnId::from("trn_0001")),
            step: None,
            event,
        }
    }

    fn start(purpose: Purpose) -> SessionEvent {
        event(Event::StepStart(StepStart {
            purpose,
            model: "m".into(),
            params: Params {
                max_output_tokens: 1,
                reasoning: Reasoning::Off,
                options: Default::default(),
            },
            tools: None,
            memory_policy: None,
            vision: false,
        }))
    }

    fn overflow(will_retry: bool) -> SessionEvent {
        event(Event::Attempt(Attempt {
            outcome: AttemptOutcome::Error,
            error: Some(ErrorInfo::new(runtime::errors::CONTEXT_OVERFLOW, "long")),
            content: Vec::new(),
            usage: None,
            retry: 0,
            will_retry,
        }))
    }

    #[test]
    fn steps_count_as_the_step_limit_counts_them() {
        let retried = event(Event::Attempt(Attempt {
            outcome: AttemptOutcome::Error,
            error: Some(ErrorInfo::new(runtime::errors::MODEL_EMPTY, "empty")),
            content: Vec::new(),
            usage: None,
            retry: 0,
            will_retry: true,
        }));
        let events = [
            start(Purpose::Reply),
            start(Purpose::Reply),
            overflow(true),
            start(Purpose::Summary),
            retried,
            start(Purpose::Reply),
            start(Purpose::Reply),
        ];
        let refs: Vec<&SessionEvent> = events.iter().collect();
        // The reply step after the overflow is free; a summary is not a step.
        assert_eq!(counted_steps(&refs), (3, true));
        let refs: Vec<&SessionEvent> = events[..2].iter().collect();
        assert_eq!(counted_steps(&refs), (2, false));
    }
}
