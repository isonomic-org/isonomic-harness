// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The estimate anchored on reported usage.
//!
//! The model server counts the tokens of a request exactly; the table
//! estimate only approximates them. The last completed reply step whose
//! reply reported its input tokens anchors the estimate of the next
//! request: those tokens, the reply's own visible output, and the table
//! count of every message added since. A `compacted` event, a new system
//! text, a new tool list or another model drop the anchor, and one whose
//! reported input is below the table estimate of its own request, or above
//! the model's context, is not used.

use super::live::Cost;
use super::HistoryView;
use crate::tokens::to_tokens;
use harness_core::*;

/// The reply step whose reported usage anchors the estimate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    /// The step.
    pub step: StepId,
    /// Input tokens the model server reported for it.
    pub input_tokens: u64,
    /// Its output less reasoning.
    pub visible_output: u64,
    /// Twelfths of every message added after that step's reply.
    pub added: u64,
}

/// The anchor with what keeps it in step.
#[derive(Clone, Debug)]
pub(super) struct Held {
    pub anchor: Anchor,
    /// The reply's model.
    model: String,
    /// The table estimate of the step's own request, in tokens.
    table: u64,
    /// Twelfths of the messages up to and including the reply's.
    base: Cost,
}

/// A reply step that may become the anchor when it completes.
#[derive(Clone, Debug)]
pub(super) struct Pending {
    step: StepId,
    model: String,
    table: u64,
    usage: Option<Usage>,
}

/// Whether a step with this policy withholds memory.
pub(crate) fn withholds(policy: Option<&MemoryPolicy>) -> bool {
    matches!(policy, Some(MemoryPolicy::Withheld | MemoryPolicy::Off))
}

fn pick(cost: Cost, held: bool) -> u64 {
    if held {
        cost.1
    } else {
        cost.0
    }
}

impl HistoryView {
    /// Twelfths of the reply request a step with this `start` would send
    /// if it were written now.
    pub(crate) fn reply_twelfths(&self, start: &StepStart) -> u64 {
        let rate = self.options.rate;
        let tools = match &start.tools {
            Some(t) => t
                .iter()
                .map(|t| crate::tokens::tool_twelfths(t, rate))
                .sum(),
            None => self.tools_twelfths,
        };
        let held = withholds(start.memory_policy.as_ref());
        let images = crate::pictures::kept_twelfths(&self.live.msgs, start);
        self.system_twelfths + tools + pick(self.live.total, held) + images
    }

    /// Table estimate, in tokens, of the request a step with this `start`
    /// in `turn` would send if it were written now.
    pub fn table_estimate(&self, turn: &TurnId, start: &StepStart) -> u64 {
        to_tokens(self.start_twelfths(turn, start))
    }

    /// The table estimates, in tokens, of the system text and of the tool
    /// list a request holds now.
    pub fn head_tokens(&self) -> (u64, u64) {
        (
            to_tokens(self.system_twelfths),
            to_tokens(self.tools_twelfths),
        )
    }

    /// The estimate the plan uses: anchored when an anchor is valid for
    /// `start` (a reply step on the anchor's model with no new tool
    /// list), else `table_estimate`.
    pub fn estimate(&self, turn: &TurnId, start: &StepStart) -> u64 {
        let usable = self.held.as_ref().filter(|h| {
            h.anchor.input_tokens >= h.table
                && start.purpose == Purpose::Reply
                && start.tools.is_none()
                && start.model == h.model
        });
        match usable {
            Some(h) => {
                let held = withholds(start.memory_policy.as_ref());
                let added = pick(self.live.total, held).saturating_sub(pick(h.base, held));
                (h.anchor.input_tokens)
                    .saturating_add(h.anchor.visible_output)
                    .saturating_add(to_tokens(added))
            }
            None => self.table_estimate(turn, start),
        }
    }

    /// `estimate - table_estimate`, never below 0.
    pub fn bias(&self, turn: &TurnId, start: &StepStart) -> u64 {
        let table = self.table_estimate(turn, start);
        self.estimate(turn, start).saturating_sub(table)
    }

    /// The anchor, when one is valid.
    pub fn anchor(&self) -> Option<&Anchor> {
        let held = self.held.as_ref();
        held.filter(|h| h.anchor.input_tokens >= h.table)
            .map(|h| &h.anchor)
    }

    /// What `event` does to the anchor, before its messages.
    pub(super) fn anchor_before(&mut self, event: &SessionEvent) {
        match &event.event {
            Event::Compacted(_) => {
                self.held = None;
                self.pending = None;
            }
            Event::System(s) if s.origin == SystemOrigin::Preset && s.text != self.system => {
                self.held = None;
            }
            Event::StepStart(s) => {
                let other = self.held.as_ref().is_some_and(|h| h.model != s.model);
                if s.tools.is_some() || (s.purpose == Purpose::Reply && other) {
                    self.held = None;
                }
            }
            _ => {}
        }
    }

    /// What `event` does to the anchor, once its messages are in.
    pub(super) fn anchor_after(&mut self, event: &SessionEvent) {
        match (&event.event, &event.step) {
            (Event::StepStart(s), Some(step)) if s.purpose == Purpose::Reply => {
                self.pending = Some(Pending {
                    step: step.clone(),
                    model: s.model.clone(),
                    table: to_tokens(self.reply_twelfths(s)),
                    usage: None,
                });
            }
            (Event::Assistant(a), Some(step)) => {
                let most = self.options.context_tokens.unwrap_or(u64::MAX);
                let reported = a.usage.filter(|u| (1..=most).contains(&u.input_tokens));
                match self.pending.as_mut().filter(|p| &p.step == step) {
                    Some(p) if !a.stop.sealed() => p.usage = reported,
                    _ => {}
                }
            }
            (Event::StepEnd(end), Some(step)) => {
                let Some(p) = self.pending.take_if(|p| &p.step == step) else {
                    return;
                };
                let completed =
                    matches!(end.outcome, StepOutcome::Complete | StepOutcome::ToolCalls);
                let (Some(usage), true) = (p.usage, completed) else {
                    return;
                };
                let Some(base) = self.base_of(step) else {
                    return;
                };
                let anchor = Anchor {
                    step: p.step,
                    input_tokens: usage.input_tokens,
                    visible_output: usage.visible_output(),
                    added: 0,
                };
                self.held = Some(Held {
                    anchor,
                    model: p.model,
                    table: p.table,
                    base,
                });
            }
            _ => {}
        }
        if let Some(h) = self.held.as_mut() {
            h.anchor.added = self.live.total.0.saturating_sub(h.base.0);
        }
    }

    /// After the messages were built again: the anchor's base anew.
    pub(super) fn anchor_rebuilt(&mut self) {
        let step = self.held.as_ref().map(|h| h.anchor.step.clone());
        match step.and_then(|s| self.base_of(&s)) {
            Some(base) => {
                if let Some(h) = self.held.as_mut() {
                    h.base = base;
                }
            }
            None => self.held = None,
        }
    }

    /// Twelfths of the messages up to and including `step`'s reply.
    fn base_of(&self, step: &StepId) -> Option<Cost> {
        let i = self.live.step_message(step)?;
        let after = self.live.cost[i + 1..]
            .iter()
            .fold(self.live.pending_cost(), |a, c| (a.0 + c.0, a.1 + c.1));
        let total = self.live.total;
        Some((total.0 - after.0, total.1 - after.1))
    }
}
