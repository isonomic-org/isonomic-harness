// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The end of a model step: a refusal, calls written as text, an empty or
//! cut reply, the reply as written, and what follows by purpose (a title,
//! a summary, calls, or the turn's end).

use super::cut::is_empty;
use super::{step_shell, text_of, Force};
use crate::machine::{view_options, Phase, Session, Step};
use crate::*;
use harness_compact::guard::{judge_summary, SummaryReply, Verdict};
use harness_compact::Probe;
use harness_log::history::carry_for;
use harness_log::tokens::text_twelfths;
use harness_log::ModelStop;

impl Session {
    pub(super) fn finish_model_step(&mut self, stop: ModelStop, usage: Usage) {
        let Some(t) = self.turn.as_mut() else { return };
        let Phase::Model(mut step) = std::mem::replace(&mut t.phase, Phase::Between) else {
            return;
        };
        if step.purpose == Purpose::Reply {
            self.take_text_calls(&mut step);
        }
        let empty = step.purpose == Purpose::Reply && is_empty(&step);
        if empty && step.empties == 0 {
            return self.empty_again(step, usage);
        }
        self.meter_reply(&step, &usage);
        let Some(t) = self.turn.as_mut() else { return };
        let continues = if step.purpose == Purpose::Reply {
            t.overflow_retries = 0;
            t.continues.take()
        } else {
            None
        };
        let id = step.id.clone();
        if step.purpose != Purpose::Title {
            let prefix = self.view.last_report().filter(|r| r.step == id).cloned();
            let report = StepReport::done(id.clone(), prefix, &usage);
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
                    usage: Some(usage),
                    retry: step.retry,
                    will_retry: false,
                }),
            );
            self.end_step(id, StepOutcome::Refused, Some(step.usage));
            match step.purpose {
                Purpose::Title => return self.finish_title(None),
                // A refused summary is not kept; the reply step runs.
                Purpose::Summary => return self.reply_step(),
                _ => return self.end_turn(TurnStop::Refused, None, None, None),
            }
        }
        if step.purpose == Purpose::Summary && !step.calls.is_empty() {
            self.called_without_tools(&step, usage);
            return self.reply_step();
        }
        // A dictation's clean-up offers no tool: a call fails the clean-up,
        // and the rules' text is used.
        if step.purpose == Purpose::Reply && self.cleanup.is_some() && !step.calls.is_empty() {
            self.called_without_tools(&step, usage);
            let err = ErrorInfo::new(runtime::errors::TOOL_NOT_NOW, runtime::NO_CALL_NOW);
            let reason = Some(runtime::NO_CALL_NOW.to_owned());
            return self.end_turn(TurnStop::Failed, reason, Some(err), None);
        }
        let stop = match stop {
            ModelStop::End => StopReason::End,
            ModelStop::ToolUse if !step.calls.is_empty() => StopReason::ToolUse,
            ModelStop::ToolUse => StopReason::End,
            ModelStop::MaxTokens => StopReason::MaxTokens,
        };
        let cut = stop == StopReason::MaxTokens;
        let cut_calls = cut && !step.calls.is_empty();
        if let Some(t) = self
            .turn
            .as_mut()
            .filter(|_| step.purpose == Purpose::Reply)
        {
            if !cut_calls {
                t.cut_calls = 0;
            }
        }
        self.emit(
            Some(id.clone()),
            Event::Assistant(Assistant {
                content: step.blocks.clone(),
                stop,
                stream: step.stream.clone(),
                usage: Some(usage),
                continues,
            }),
        );
        if step.purpose == Purpose::Reply {
            self.report_reply(&id, &usage);
        }
        match step.purpose {
            Purpose::Title => {
                self.end_step(id, StepOutcome::Complete, Some(step.usage));
                self.finish_title(crate::title::from_reply(&text_of(&step.blocks)));
            }
            Purpose::Summary => {
                self.end_step(id, StepOutcome::Complete, Some(step.usage));
                self.summary_done(&step, cut);
            }
            _ if !step.calls.is_empty() && self.wrapping_up() => self.wrap_up_calls(step),
            _ if cut_calls => self.cut_calls(step),
            _ if !step.calls.is_empty() => self.begin_calls(step),
            _ => {
                self.end_step(id, StepOutcome::Complete, Some(step.usage));
                let turn = self.turn.as_ref().map(|t| t.id.clone());
                if let Some(turn) = turn {
                    use crate::interceptors::{ask_all, strict};
                    let said = strict(ask_all(&mut self.links, |l| l.turn_stopping(&turn)));
                    if let Link::Deny(reason) = said {
                        return self.end_turn(TurnStop::Failed, Some(reason), None, None);
                    }
                }
                // A second empty reply in the step: no answer.
                let reason = empty.then(|| runtime::NO_ANSWER.to_owned());
                self.end_turn(TurnStop::Done, reason, None, None);
            }
        }
    }
}

impl Session {
    /// A reply that called a tool where none is offered (a summary, a
    /// dictation's clean-up): nothing is run or recorded as a call. The
    /// step is one failed attempt.
    fn called_without_tools(&mut self, step: &Step, usage: Usage) {
        let id = step.id.clone();
        let err = ErrorInfo::new(runtime::errors::TOOL_NOT_NOW, runtime::NO_CALL_NOW);
        self.emit(
            Some(id.clone()),
            Event::Attempt(Attempt {
                outcome: AttemptOutcome::Error,
                error: Some(err),
                content: step.blocks.clone(),
                usage: Some(usage),
                retry: step.retry,
                will_retry: false,
            }),
        );
        self.end_step(id, StepOutcome::Failed, Some(step.usage));
    }

    /// A summary step's reply is written: when the guard keeps it, record
    /// the summary, standing for every turn summarised so far and carrying
    /// the person's recent typed text; then run the reply step, which
    /// plans again with summaries off when the reply was not kept.
    fn summary_done(&mut self, step: &Step, cut: bool) {
        let (new, before) = step.summary.clone().unwrap_or_default();
        let turn = self.turn.as_ref().map(|t| t.id.clone());
        let probe = Probe {
            rate: self.view.options().rate,
            session: self.id.clone(),
            turn: turn.unwrap_or_else(|| TurnId::from("")),
            start: self.reply_start(),
        };
        let view = &self.view;
        let turns: Vec<TurnId> = view
            .done_turns()
            .iter()
            .filter(|t| view.is_summarized(t) || new.contains(t))
            .cloned()
            .collect();
        let cfg = self.compaction_config(&probe.turn, &probe.start, true, Force::No);
        let rate = view.options().rate;
        let carry = carry_for(&self.events, &turns, cfg.keep_user_tokens, rate);
        let text = text_of(&step.blocks);
        let without = view
            .table_estimate(&probe.turn, &probe.start)
            .saturating_add(cfg.bias);
        let kept = self.with_open_items(&text);
        let mut c =
            harness_compact::summarized_carrying(&self.events, &probe, turns, carry, kept, before);
        // Like the plan's numbers, the estimates carry the view's bias.
        c.tokens_after = c.tokens_after.saturating_add(cfg.bias);
        let reply = SummaryReply {
            text: &text,
            cut,
            called: false,
            tokens_without: without,
            tokens_with: c.tokens_after,
        };
        if judge_summary(&reply) == Verdict::Keep {
            self.compacted(c);
        }
        self.reply_step();
    }
}

impl Session {
    /// The summary as it is kept: the model's text, then the open to-do
    /// items and plan step (AGT-12).
    fn with_open_items(&self, text: &str) -> String {
        harness_compact::with_open_items(text, &self.events, self.open_items_chars())
    }

    /// Adds the usage of one attempt of the running step to the turn's
    /// usage and meter.
    pub(crate) fn meter_attempt(&mut self, usage: &Usage) {
        if let Some(t) = self.turn.as_mut() {
            t.usage = t.usage.plus(*usage);
            t.meter.add(usage);
        }
    }

    /// A done reply's usage. One that reports none is recorded as none,
    /// and the meter counts the estimate of its request and of its text
    /// instead; reasoning counts as output.
    pub(super) fn meter_reply(&mut self, step: &Step, usage: &Usage) {
        if *usage != Usage::default() {
            return self.meter_attempt(usage);
        }
        let rate = view_options(&self.cfg).rate;
        let said: u64 = (step.blocks.iter())
            .map(|b| match b {
                Block::Text { text } | Block::Reasoning { text, .. } => text_twelfths(text, rate),
                _ => 0,
            })
            .sum();
        let guess = Usage {
            input_tokens: step.estimate,
            output_tokens: said.div_ceil(12),
            ..Usage::default()
        };
        if let Some(t) = self.turn.as_mut() {
            t.meter.add(&guess);
        }
    }
}
