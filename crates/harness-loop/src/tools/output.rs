// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A running call's output: its result, or a question for the person.

use super::State;
use crate::machine::Session;
use crate::*;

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
}
