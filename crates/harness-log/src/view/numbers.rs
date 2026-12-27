// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The numbers a compaction plan weighs: results it may trim and the
//! estimate of a request after a compaction that is not written.
//!
//! Most logs are sums by turn: a turn's messages hold only its own
//! events, so leaving a turn out takes away exactly its twelfths, and a
//! trim takes away what its result loses. When that does not hold (a
//! continued reply grew an earlier turn's message, a result stands apart
//! from its step, a call has two results, or a memory block may move to
//! another turn), the view builds the messages again from its log under
//! the weighed compaction, as `request_for` would.

use super::anchor::withholds;
use super::live::{part_cost, texts_of, Cost, Globals, Live, Shown};
use super::HistoryView;
use crate::history::{carried_text, summary_ask, summary_text, trim_text, NOT_SHOWN};
use crate::model::Part;
use crate::pages::{older_page_views, worth_trimming, PAGE_HEAD_BYTES};
use crate::tokens::{message_twelfths, part_twelfths, text_twelfths, to_tokens};
use harness_core::offer::TrimRule;
use harness_core::*;

/// A tool result a plan may trim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrimCandidate {
    /// The call whose result it is.
    pub call: CallId,
    /// Bytes of the result's text as recorded.
    pub original_bytes: u64,
    /// Twelfths the request loses when the result is cut to the rule.
    pub saving: u64,
    /// The same, in a request whose memory is withheld.
    pub saving_withheld: u64,
    /// The turn whose message holds the result.
    pub turn: Option<TurnId>,
    /// Bytes the cut keeps from the result's start.
    pub head_bytes: u64,
    /// Bytes it keeps from the end.
    pub tail_bytes: u64,
}

impl TrimCandidate {
    fn saving_for(&self, held: bool) -> u64 {
        if held {
            self.saving_withheld
        } else {
            self.saving
        }
    }
}

/// A compaction the plan weighs, as its `compacted` event would hold it.
#[derive(Clone, Copy, Debug)]
pub struct Weigh<'a> {
    /// The open turn.
    pub turn: &'a TurnId,
    /// The probed reply step's start.
    pub start: &'a StepStart,
    /// The rule the trims cut with.
    pub rule: TrimRule,
    /// The results trimmed.
    pub trims: &'a [TrimCandidate],
    /// The summary or the fixed note, with the turns it stands for.
    pub summary: Option<&'a Summary>,
    /// Weigh the request of a summary step in the open turn instead of
    /// the reply step's.
    pub summary_step: bool,
}

fn pick(cost: Cost, held: bool) -> u64 {
    if held {
        cost.1
    } else {
        cost.0
    }
}

impl HistoryView {
    /// Shown results longer than `rule.over_bytes`, not yet trimmed,
    /// oldest first: those outside the last reply of `open`, then the
    /// results of that reply.
    pub fn candidates(
        &self,
        rule: TrimRule,
        open: &TurnId,
    ) -> (Vec<TrimCandidate>, Vec<TrimCandidate>) {
        let last = match &self.last_reply {
            Some((Some(t), step)) if t == open => Some(step),
            _ => None,
        };
        let (mut early, mut late) = (Vec::new(), Vec::new());
        for s in &self.live.shown {
            if s.text_len <= rule.over_bytes || self.globals.trims.contains_key(&s.call) {
                continue;
            }
            let c = self.candidate(s, rule);
            match last.is_some() && s.step.as_ref() == last {
                true => late.push(c),
                false => early.push(c),
            }
        }
        (early, late)
    }

    /// The older page views ([`older_page_views`]) a plan trims first,
    /// oldest first: shown, not yet trimmed and longer than
    /// [`PAGE_HEAD_BYTES`] by more than the trim's note, each cut to that
    /// head and no tail.
    pub fn page_views(&self) -> Vec<TrimCandidate> {
        let rule = TrimRule {
            over_bytes: PAGE_HEAD_BYTES,
            head_bytes: PAGE_HEAD_BYTES,
            tail_bytes: 0,
        };
        let older = older_page_views(&self.log);
        let shown = |call: &CallId| self.live.shown.iter().find(|s| &s.call == call);
        older
            .iter()
            .filter_map(shown)
            .filter(|s| worth_trimming(s.text_len) && !self.globals.trims.contains_key(&s.call))
            .map(|s| self.candidate(s, rule))
            .collect()
    }

    fn candidate(&self, s: &Shown, rule: TrimRule) -> TrimCandidate {
        let (saving, saving_withheld) = self.saving(&s.call, rule);
        TrimCandidate {
            call: s.call.clone(),
            original_bytes: s.text_len,
            saving,
            saving_withheld,
            turn: s.owner.clone(),
            head_bytes: rule.head_bytes,
            tail_bytes: rule.tail_bytes,
        }
    }

    /// Results longer than `rule.over_bytes`, not yet trimmed, oldest
    /// first, leaving out the results of `open`'s last reply.
    pub fn trim_candidates(&self, rule: TrimRule, open: &TurnId) -> Vec<TrimCandidate> {
        self.candidates(rule, open).0
    }

    fn saving(&self, call: &CallId, rule: TrimRule) -> Cost {
        let Some(part @ Part::ToolResult { content, .. }) = self.live.result_part(call) else {
            return (0, 0);
        };
        let rate = self.options.rate;
        let text = trim_text(&texts_of(content), rule.head_bytes, rule.tail_bytes);
        let cut = text_twelfths(&text, rate);
        let whole = part_cost(part, rate);
        (whole.0.saturating_sub(cut), whole.1.saturating_sub(cut))
    }

    /// Completed turns a summary may replace: every turn that ended
    /// before `current` and is not summarised, but the newest `keep`
    /// (summarised turns count among those).
    pub fn summarizable(&self, current: &TurnId, keep: u32) -> Vec<TurnId> {
        let done: Vec<&TurnId> = self.done.iter().filter(|t| *t != current).collect();
        let n = done.len().saturating_sub(keep as usize);
        done[..n]
            .iter()
            .filter(|t| !self.globals.summarized.contains(**t))
            .map(|t| (*t).clone())
            .collect()
    }

    /// Which of `turns` a summary of them would carry the typed text of,
    /// within `allowance` tokens (`history::carry_for` on the view's log).
    pub fn carry_for(&self, turns: &[TurnId], allowance: u64) -> Vec<TurnId> {
        crate::history::carry_for(&self.log, turns, allowance, self.options.rate)
    }

    /// Twelfths of the summary message as it stands (0 with none).
    pub fn summary_twelfths(&self) -> u64 {
        self.live.summary_msg.map_or(0, |i| self.live.cost[i].0)
    }

    /// The table estimate, in tokens, of the request `w` describes, as
    /// `request_for` would build it with the weighed `compacted` event
    /// written before the step.
    pub fn weigh(&self, w: &Weigh<'_>) -> u64 {
        to_tokens(self.weigh_twelfths(w))
    }

    pub(crate) fn weigh_twelfths(&self, w: &Weigh<'_>) -> u64 {
        let reaches = w.summary.is_some() || w.summary_step;
        let fast = !self.live.tangled && !(reaches && self.globals.newest_memory.is_some());
        match fast {
            true => self.sums(w),
            false => self.render(w),
        }
    }

    fn sums(&self, w: &Weigh<'_>) -> u64 {
        let held = withholds(w.start.memory_policy.as_ref());
        let saved = |turn: Option<&TurnId>| -> u64 {
            let mine = w
                .trims
                .iter()
                .filter(|t| turn.is_none_or(|x| t.turn.as_ref() == Some(x)));
            mine.map(|t| t.saving_for(held)).sum()
        };
        let turn_cost = |t: &TurnId| {
            let cost = self.live.turns.get(t).copied().unwrap_or_default();
            pick(cost, held).saturating_sub(saved(Some(t)))
        };
        let messages = pick(self.live.total, held) - saved(None);
        if w.summary_step {
            return self.summary_frame() + messages - turn_cost(w.turn);
        }
        let base = self.reply_twelfths(w.start) - pick(self.live.total, held) + messages;
        let Some(s) = w.summary else { return base };
        let removed: u64 = s.turns.iter().map(turn_cost).sum();
        base - removed - self.summary_twelfths() + self.summary_message(s)
    }

    /// Twelfths of a summary step's request but its messages: the reply's
    /// system text and tools, and the instruction.
    fn summary_frame(&self) -> u64 {
        let ask = message_twelfths(&summary_ask(), self.options.rate);
        self.system_twelfths + self.tools_twelfths + ask
    }

    /// Twelfths of the summary message once `s` is written.
    fn summary_message(&self, s: &Summary) -> u64 {
        let rate = self.options.rate;
        let mut parts = Vec::new();
        if s.text == NOT_SHOWN {
            parts.extend(self.globals.summary.as_deref().map(summary_text));
            parts.push(s.text.clone());
            parts.extend(self.globals.carried.clone());
        } else {
            parts.push(summary_text(&s.text));
            parts.extend(carried_text(&self.log, &s.carry));
        }
        let content = parts.into_iter().map(|text| Part::Summary { text });
        let parts: u64 = content.map(|p| part_twelfths(&p, rate)).sum();
        parts + crate::tokens::MESSAGE_TWELFTHS
    }

    fn render(&self, w: &Weigh<'_>) -> u64 {
        let mut g = Globals::default();
        for e in &self.log {
            g.take(e);
        }
        let trimmed = w.trims.iter().map(|t| Trim {
            call: t.call.clone(),
            original_bytes: t.original_bytes,
            head_bytes: t.head_bytes,
            tail_bytes: t.tail_bytes,
        });
        g.compacted(&Compacted {
            through_seq: 0,
            trimmed: trimmed.collect(),
            summary: w.summary.cloned(),
            tokens_before: 0,
            tokens_after: 0,
        });
        if w.summary_step {
            g.dropped.insert(w.turn.clone());
        }
        g.newest_memory = g.newest(&self.log, &self.purposes);
        g.carried_from(&self.log);
        let rate = self.options.rate;
        let mut live = Live::new(Some(rate));
        live.set_frame(self.framed);
        for e in &self.log {
            live.push(e, &g, &self.purposes);
        }
        let held = withholds(w.start.memory_policy.as_ref());
        let messages = pick(live.total, held);
        if w.summary_step {
            return self.summary_frame() + messages;
        }
        self.reply_twelfths(w.start) - pick(self.live.total, held) + messages
    }
}
