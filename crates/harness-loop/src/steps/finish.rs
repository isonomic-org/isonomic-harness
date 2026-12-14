// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The end of a model step: a refusal, the reply as written, and what
//! follows by purpose (a title, a summary, calls, or the turn's end).

use super::{step_shell, text_of};
use crate::machine::{Phase, Session, Step};
use crate::*;
use harness_compact::Probe;
use harness_log::ModelStop;

impl Session {
    pub(super) fn finish_model_step(&mut self, stop: ModelStop) {
        let Some(t) = self.turn.as_mut() else { return };
        let Phase::Model(step) = std::mem::replace(&mut t.phase, Phase::Between) else {
            return;
        };
        t.usage = t.usage.plus(step.usage);
        t.meter.add(&step.usage);
        let continues = if step.purpose == Purpose::Reply {
            t.continues.take()
        } else {
            None
        };
        let id = step.id.clone();
        if step.purpose != Purpose::Title {
            let prefix = self.view.last_report().filter(|r| r.step == id).cloned();
            let report = StepReport::done(id.clone(), prefix, &step.usage);
            self.out.push(Output::Report(Report::Step(report)));
        }
        let Some(t) = self.turn.as_mut() else { return };
        // Keep the step's start time for step.end.
        t.phase = Phase::Model(Step {
            blocks: Vec::new(),
            stream: Vec::new(),
            calls: Vec::new(),
            ..step_shell(&step)
        });
        if let Some(text) = step.refusal.clone() {
            let mut content = step.blocks.clone();
            content.push(Block::text(text));
            self.emit(
                Some(id.clone()),
                Event::Attempt(Attempt {
                    outcome: AttemptOutcome::Refused,
                    error: None,
                    content,
                    usage: Some(step.usage),
                    retry: step.retry,
                    will_retry: false,
                }),
            );
            self.end_step(id, StepOutcome::Refused, Some(step.usage));
            if step.purpose == Purpose::Title {
                self.heuristic_title();
                self.turn = None;
                return self.claim();
            }
            return self.end_turn(TurnStop::Refused, None, None, None);
        }
        let stop = match stop {
            ModelStop::End => StopReason::End,
            ModelStop::ToolUse if !step.calls.is_empty() => StopReason::ToolUse,
            ModelStop::ToolUse => StopReason::End,
            ModelStop::MaxTokens => StopReason::MaxTokens,
        };
        self.emit(
            Some(id.clone()),
            Event::Assistant(Assistant {
                content: step.blocks.clone(),
                stop,
                stream: step.stream.clone(),
                usage: Some(step.usage),
                continues,
            }),
        );
        match step.purpose {
            Purpose::Title => {
                self.end_step(id, StepOutcome::Complete, Some(step.usage));
                match crate::title::from_reply(&text_of(&step.blocks)) {
                    None => self.heuristic_title(),
                    Some(title) => {
                        let source = TitleSource::Model;
                        self.emit(None, Event::Title(Title { title, source }));
                    }
                }
                self.turn = None;
                self.claim();
            }
            Purpose::Summary => {
                self.end_step(id, StepOutcome::Complete, Some(step.usage));
                let (turns, before) = step.summary.clone().unwrap_or_default();
                let probe = Probe {
                    session: self.id.clone(),
                    turn: self
                        .turn
                        .as_ref()
                        .map(|t| t.id.clone())
                        .unwrap_or_else(|| TurnId::from("")),
                    start: self.reply_start(),
                };
                let mut c = harness_compact::summarized(
                    &self.events,
                    &probe,
                    turns,
                    text_of(&step.blocks),
                    before,
                );
                // Like the plan's numbers, the estimate after carries the
                // view's bias.
                c.tokens_after += self.view.bias(&probe.turn, &probe.start);
                self.emit(None, Event::Compacted(c));
                self.reply_step();
            }
            _ if !step.calls.is_empty() => self.begin_calls(step),
            _ => {
                self.end_step(id, StepOutcome::Complete, Some(step.usage));
                let turn = self.turn.as_ref().map(|t| t.id.clone());
                if let Some(turn) = turn {
                    for l in &mut self.links {
                        if let Link::Deny(reason) = l.turn_stopping(&turn) {
                            return self.end_turn(TurnStop::Failed, Some(reason), None, None);
                        }
                    }
                }
                self.end_turn(TurnStop::Done, None, None, None);
            }
        }
    }
}
