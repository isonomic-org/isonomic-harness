// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Live reports of a step: how much of its request's leading part the
//! previous request already held, and how full the model's context is.
//! Never stored, never replayed, and read by no plan.

use crate::machine::Session;
use crate::Output;
use harness_core::*;
use harness_log::view::PrefixReport;

/// What the loop reports beside a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// Emitted right before the `Output::Request` of a reply or summary
    /// step (again before a retry's), and once more when its reply is
    /// done.
    Step(StepReport),
    /// Emitted after the `step.start` of every reply and summary step,
    /// after every `compacted` event, and when a reply is done.
    Context(ContextReport),
    /// The answer to [`Input::Compact`](crate::Input::Compact).
    CompactAccepted {
        /// The estimate of the next request as the log stands, in tokens.
        tokens_now: u64,
        /// The estimate expected after the compaction.
        tokens_expected: u64,
    },
}

/// Prefix reuse of one step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepReport {
    /// The step.
    pub step: StepId,
    /// The comparison with the previous reply or summary request. `None`
    /// on the first request after a load.
    pub prefix: Option<PrefixReport>,
    /// Input tokens the model server reported. `None` until the reply is
    /// done, and when it reported no usage.
    pub input_tokens: Option<u64>,
    /// The part of the input the model server reused.
    pub cached_tokens: Option<u64>,
}

impl StepReport {
    /// The report of a step whose reply is done with `usage`: both counts
    /// are absent when the usage is all zero.
    pub fn done(step: StepId, prefix: Option<PrefixReport>, usage: &Usage) -> Self {
        let none = *usage == Usage::default();
        StepReport {
            step,
            prefix,
            input_tokens: (!none).then_some(usage.input_tokens),
            cached_tokens: (!none).then_some(usage.cached_tokens),
        }
    }
}

/// What a context report is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextKind {
    /// A step's request is about to be made.
    Step,
    /// A reply was done; `input_tokens` and `cached_tokens` are set when
    /// the model server reported them.
    Reply,
    /// A `compacted` event was written; `before` and `after` are set.
    Compaction,
}

/// How full the model's context is, in estimated tokens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextReport {
    /// The session.
    pub session: SessionId,
    /// What happened.
    pub kind: ContextKind,
    /// The step, absent for `Compaction`.
    pub step: Option<StepId>,
    /// The estimate of the request; after a reply, of the next one.
    pub used: u64,
    /// The most a request may hold. Absent when the model's context size
    /// is not known.
    pub window: Option<u64>,
    /// The size over which the thread is compacted.
    pub budget: u64,
    /// The share of `used` that is the system text.
    pub system: u64,
    /// The share of `used` that is the tool list.
    pub tools: u64,
    /// The share of `used` that is messages: `system + tools + messages`
    /// equals `used`.
    pub messages: u64,
    /// Input tokens the model server reported (`Reply` only).
    pub input_tokens: Option<u64>,
    /// The part of the input the model server reused (`Reply` only).
    pub cached_tokens: Option<u64>,
    /// The estimate before a compaction (`Compaction` only).
    pub before: Option<u64>,
    /// The estimate after it (`Compaction` only); equals `used`.
    pub after: Option<u64>,
}

impl Session {
    /// How full a request of `used` tokens leaves the context.
    fn context_of(&self, kind: ContextKind, used: u64) -> ContextReport {
        let overflows = self.view.overflows();
        let (system, tools) = self.view.head_tokens();
        let system = system.min(used);
        let tools = tools.min(used - system);
        ContextReport {
            session: self.id.clone(),
            kind,
            step: None,
            used,
            window: self.cfg.window_after(overflows),
            budget: self.cfg.budget_after(overflows),
            system,
            tools,
            messages: used - system - tools,
            input_tokens: None,
            cached_tokens: None,
            before: None,
            after: None,
        }
    }

    fn report_context(&mut self, report: ContextReport) {
        self.out.push(Output::Report(Report::Context(report)));
    }

    /// The estimate of the request a step with `start` would make now.
    fn used(&self, start: &StepStart) -> u64 {
        let turn = self.turn.as_ref().map(|t| t.id.clone());
        let turn = turn.unwrap_or_else(|| TurnId::from(""));
        self.view.estimate(&turn, start)
    }

    /// `step`, begun with `start`, is about to make its request.
    pub(crate) fn report_step(&mut self, step: &StepId, start: &StepStart) {
        let mut report = self.context_of(ContextKind::Step, self.used(start));
        report.step = Some(step.clone());
        self.report_context(report);
    }

    /// The reply of `step` is written, with the usage it reported.
    pub(crate) fn report_reply(&mut self, step: &StepId, usage: &Usage) {
        let used = self.used(&self.reply_start());
        let mut report = self.context_of(ContextKind::Reply, used);
        report.step = Some(step.clone());
        if *usage != Usage::default() {
            report.input_tokens = Some(usage.input_tokens);
            report.cached_tokens = Some(usage.cached_tokens);
        }
        self.report_context(report);
    }

    /// Writes a compaction and reports it.
    pub(crate) fn compacted(&mut self, c: Compacted) {
        let (before, after) = (c.tokens_before, c.tokens_after);
        self.emit(None, Event::Compacted(c));
        if let Some(t) = self.turn.as_mut() {
            t.recover = false;
        }
        let mut report = self.context_of(ContextKind::Compaction, after);
        report.before = Some(before);
        report.after = Some(after);
        self.report_context(report);
    }
}
