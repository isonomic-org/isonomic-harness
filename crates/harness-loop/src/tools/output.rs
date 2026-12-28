// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A running call's output: its result, or a question for the person;
//! the person's answer and an approval decision.

use super::State;
use crate::ask;
use crate::machine::Session;
use crate::*;
use harness_tools::ToolDone;

impl Session {
    pub(crate) fn tool_output(&mut self, id: CallId, output: ToolOutput) {
        let running = self
            .calls_mut()
            .and_then(|c| c.calls.get(&id))
            .is_some_and(|c| c.state == State::Running);
        if !running {
            self.out.push(Output::Refused(Refusal::NotOpen));
            return;
        }
        let late = self
            .calls_mut()
            .and_then(|c| c.calls.get(&id))
            .is_some_and(|c| c.record.kind == ToolKind::Client)
            && !self.client.finish(&id);
        if late {
            self.out.push(Output::Refused(Refusal::NotOpen));
            return;
        }
        // Answered while shown awaiting the app: say so before going on.
        self.settle_awaiting();
        match output {
            ToolOutput::Done(done) => self.finish(&id, done, true),
            ToolOutput::Ask(_) if self.questions_dismissed() => {
                let done = ToolDone::error(ask::ASK_DISMISSED, ask::DISMISSED);
                self.finish(&id, done, true);
            }
            ToolOutput::Ask(q) => {
                let question = QuestionId::new(self.next_id("qst"));
                let step = self.calls_mut().map(|c| c.step.clone());
                self.emit(
                    step,
                    Event::Question(Question {
                        question: question.clone(),
                        call: Some(id.clone()),
                        prompt: q.prompt.clone(),
                        options: q.options.clone(),
                        multiple: q.multiple,
                        free_text: q.free_text,
                    }),
                );
                if let Some(c) = self.calls_mut().and_then(|c| c.calls.get_mut(&id)) {
                    c.state = State::Question(question, q);
                }
            }
        }
    }

    pub(crate) fn answer(&mut self, a: Answer) {
        let found = self.calls_mut().and_then(|c| {
            c.calls.iter().find_map(|(id, x)| match &x.state {
                State::Question(q, spec) if q == &a.question => Some((id.clone(), spec.clone())),
                _ => None,
            })
        });
        let Some((id, spec)) = found else {
            self.out.push(Output::Refused(Refusal::NotOpen));
            return;
        };
        let step = self.calls_mut().map(|c| c.step.clone());
        self.emit(step, Event::Answer(a.clone()));
        let text = if a.reason == Some(AnswerReason::MovedOn) {
            runtime::MOVED_ON.to_string()
        } else if a.skipped {
            ask::SKIPPED.to_string()
        } else {
            let mut parts: Vec<String> = a
                .selected
                .iter()
                .map(|s| {
                    spec.options
                        .iter()
                        .find(|o| &o.id == s)
                        .map_or(s.clone(), |o| o.label.clone())
                })
                .collect();
            parts.extend(a.text.clone().filter(|t| !t.trim().is_empty()));
            parts.join(", ")
        };
        self.finish(&id, ToolDone::ok(text), true);
    }

    /// The person sent a message while a question was open: the question
    /// closes as moved on, and the turn goes on without its answer. The
    /// message waits for its own turn.
    pub(crate) fn moved_on(&mut self) {
        let open: Vec<QuestionId> = self.calls_mut().map_or_else(Vec::new, |c| {
            let states = c.calls.values().map(|x| &x.state);
            let asked = states.filter_map(|s| match s {
                State::Question(q, _) => Some(q.clone()),
                _ => None,
            });
            asked.collect()
        });
        for question in open {
            self.answer(super::host_skipped(question, Some(AnswerReason::MovedOn)));
        }
    }

    pub(crate) fn decision(&mut self, d: ApprovalDecision) {
        let found = self.calls_mut().and_then(|c| {
            c.calls.iter().find_map(|(id, x)| match &x.state {
                State::Approval(a, _) if a == &d.approval => Some(id.clone()),
                _ => None,
            })
        });
        let Some(id) = found else {
            self.out.push(Output::Refused(Refusal::NotOpen));
            return;
        };
        self.decide(id, d);
    }
}
