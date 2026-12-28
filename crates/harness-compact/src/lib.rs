// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isonomic Harness compaction.
//!
//! Before a reply step, the loop asks [`plan`] whether the request it is
//! about to make fits the budget. If not:
//!
//! 1. **Trim first.** Older views of a page ([`older_page_views`]) are
//!    cut to their head, oldest first; then tool results longer than the
//!    threshold are cut to head and tail, oldest first, until the request
//!    fits.
//! 2. **Then summarize,** only when the hardware profile allows it: older
//!    completed turns are replaced by a summary that a `summary` step writes.
//!
//! Compaction is itself an event (`compacted`), recorded before the step it
//! serves, so replaying the log rebuilds every request exactly: harness-log
//! applies trims and summaries from their position on.
//!
//! A summary step summarizes every completed turn before the current one;
//! the most recent `keep_turns` of them stay verbatim as well.
//!
//! The budget is soft: when nothing more is allowed, the step runs over
//! it. The model's window ([`Config::window`]: its context less room for
//! the reply) is hard: a request never goes out larger than it.
//!
//! 3. **Against the window, give up kept turns,** one at a time, so the
//!    summary replaces more of them.
//! 4. **Against the window, without a summary step** (not allowed, or its
//!    own request would not fit): the oldest turns are replaced by a fixed
//!    note, [`NOT_SHOWN`], with no model step. The log keeps them.
//! 5. The current turn and the system prompt always stay. If they alone
//!    pass the window, the plan is [`Plan::TooLarge`] and nothing is sent.

use harness_core::*;
use harness_log::history::{carry_for, request_for};
use harness_log::tokens::Rate;
use std::collections::{BTreeMap, BTreeSet};

pub mod guard;
mod open_items;
mod pages;
pub use open_items::with_open_items;
pub use pages::{older_page_views, PAGE_HEAD_BYTES};
mod summary;
pub mod view_plan;
#[allow(deprecated)]
pub use summary::summarized;
pub use summary::summarized_carrying;
use summary::summary_request;
pub use view_plan::{expected_after, plan_view};

/// Compaction settings (from the preset, with the profile applied).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// Compact when the request's estimate exceeds this.
    pub budget_tokens: u64,
    /// Results longer than this (in bytes of text) may be trimmed.
    pub trim_over_bytes: u64,
    /// Bytes kept from a trimmed result's start.
    pub head_bytes: u64,
    /// Bytes kept from its end.
    pub tail_bytes: u64,
    /// Whether summaries are allowed on this session's profile.
    pub summaries: bool,
    /// Recent completed turns never replaced by a summary.
    pub keep_turns: u32,
    /// The model's context size. `None`: unknown, and only the budget
    /// applies.
    pub context_tokens: Option<u64>,
    /// Room kept in the context for a reply.
    pub reply_tokens: u64,
    /// The estimate a compaction aims at, in tokens: 70 percent of
    /// `budget_tokens`. `plan` stops trimming once the estimate is at or
    /// under it. A value over `budget_tokens` counts as `budget_tokens`.
    pub low_water: u64,
    /// Estimated tokens of typed user text carried after a summary
    /// (`Offer.keep_user_tokens`).
    pub keep_user_tokens: u64,
    /// A person asked for a compaction: the trigger is `low_water`
    /// instead of `budget_tokens`, and a summary covers every completed
    /// turn but the newest `keep_turns` even when trims alone reach the
    /// low-water mark.
    pub force: bool,
    /// Factor applied to the window after a context overflow, in
    /// percent: 100, 85 or 70.
    pub window_percent: u32,
    /// Tokens added to every table estimate of this plan: the view's
    /// bias for the step. 0 when no anchor is valid.
    pub bias: u64,
}

impl Config {
    /// The most a reply step's request may hold: the context less room
    /// for the reply, times `window_percent`.
    pub fn window(&self) -> Option<u64> {
        self.context_tokens
            .map(|c| self.percent(c.saturating_sub(self.reply_tokens)))
    }

    /// The most a summary step's request may hold: the context less room
    /// for the summary (at most half the context), times
    /// `window_percent`.
    pub fn summary_window(&self) -> Option<u64> {
        self.context_tokens
            .map(|c| self.percent(c - u64::from(SUMMARY_TOKENS).min(c / 2)))
    }

    fn percent(&self, tokens: u64) -> u64 {
        tokens * u64::from(self.window_percent) / 100
    }

    /// The trigger: `low_water` when `force`, else `budget_tokens`, and
    /// never above `window()`.
    pub fn trigger(&self) -> u64 {
        let t = if self.force {
            self.low_water()
        } else {
            self.budget_tokens
        };
        self.window().map_or(t, |w| t.min(w))
    }

    /// The low-water mark, never above the budget.
    pub fn low_water(&self) -> u64 {
        self.low_water.min(self.budget_tokens)
    }

    /// Whether an estimate fits the window (always, with none).
    pub fn in_window(&self, tokens: u64) -> bool {
        self.window().is_none_or(|w| tokens <= w)
    }
}

/// What stands in for turns left out of a request to fit the window. A
/// summary a model wrote earlier stays, with this note beside it.
pub use harness_log::history::NOT_SHOWN;

/// The reply step the loop is about to start.
#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    /// The session.
    pub session: SessionId,
    /// The current turn.
    pub turn: TurnId,
    /// The step's `step.start`, as it would be written.
    pub start: StepStart,
    /// The model's measured token rate, which every estimate counts with:
    /// the one the session's view has.
    pub rate: Rate,
}

/// What to do before the step.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// The request fits; nothing to record.
    Fits {
        /// The estimate.
        tokens: u64,
    },
    /// Record this `compacted` event (trims only). `tokens_after` may
    /// still exceed the budget when nothing more is allowed; the step then
    /// runs as is.
    Compact(Compacted),
    /// Trimming is not enough. Record `trim` if present, run a summary
    /// step, then record [`summarized`] with its text.
    Summarize {
        /// Trims to record first.
        trim: Option<Compacted>,
        /// The turns the summary will replace.
        turns: Vec<TurnId>,
        /// The estimate before any compaction.
        tokens_before: u64,
    },
    /// The system prompt and the current turn alone pass the model's
    /// window. Nothing may be sent; the turn fails.
    TooLarge {
        /// The smallest the request can be made.
        tokens: u64,
        /// The window it has to fit.
        window: u64,
    },
}

/// The text of a result as harness-log renders it for trimming.
pub(crate) fn result_text(blocks: &[Block]) -> String {
    blocks
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn with(
    events: &[SessionEvent],
    probe: &Probe,
    extra: Vec<(Option<StepId>, Event)>,
) -> Vec<SessionEvent> {
    let mut out = events.to_vec();
    let (mut seq, at) = events.last().map(|e| (e.seq, e.at)).unwrap_or_default();
    for (step, event) in extra {
        seq += 1;
        out.push(SessionEvent {
            session: probe.session.clone(),
            seq,
            at,
            turn: Some(probe.turn.clone()),
            step,
            event,
        });
    }
    out
}

/// The estimate for the probed step's request, after `compacted` (if any).
pub fn estimate(events: &[SessionEvent], probe: &Probe, compacted: Option<&Compacted>) -> u64 {
    let step = StepId::from("probe");
    let mut extra = Vec::new();
    if let Some(c) = compacted {
        extra.push((None, Event::Compacted(c.clone())));
    }
    extra.push((Some(step.clone()), Event::StepStart(probe.start.clone())));
    request_for(&with(events, probe, extra), &step)
        .map(|r| r.estimate_with(probe.rate))
        .unwrap_or(0)
}

/// Results a plan may trim, oldest first: shown in the probed request,
/// not trimmed yet and longer than the threshold. Those of the open
/// turn's last reply come apart: they are trimmed only when nothing else
/// fits the window.
type Candidates = (Vec<(CallId, u64)>, Vec<(CallId, u64)>);

fn candidates(events: &[SessionEvent], probe: &Probe, cfg: &Config) -> Candidates {
    let mut trimmed = BTreeSet::new();
    let mut call_step = BTreeMap::new();
    let mut last = None;
    for e in events {
        match &e.event {
            Event::Compacted(c) => trimmed.extend(c.trimmed.iter().map(|t| t.call.clone())),
            Event::ToolCall(c) => {
                if let Some(s) = &e.step {
                    call_step.insert(c.call.clone(), s.clone());
                }
            }
            Event::StepStart(s)
                if s.purpose == Purpose::Reply && e.turn.as_ref() == Some(&probe.turn) =>
            {
                last = e.step.clone();
            }
            _ => {}
        }
    }
    let shown = shown_results(events, probe);
    let (mut early, mut late) = (Vec::new(), Vec::new());
    for e in events {
        let Event::ToolResult(r) = &e.event else {
            continue;
        };
        let len = result_text(&r.content).len() as u64;
        if trimmed.contains(&r.call) || !shown.contains(&r.call) || len <= cfg.trim_over_bytes {
            continue;
        }
        let step = call_step.get(&r.call).or(e.step.as_ref());
        match last.is_some() && step == last.as_ref() {
            true => late.push((r.call.clone(), len)),
            false => early.push((r.call.clone(), len)),
        }
    }
    (early, late)
}

/// The calls whose results the probed request shows.
pub(crate) fn shown_results(events: &[SessionEvent], probe: &Probe) -> BTreeSet<CallId> {
    let step = StepId::from("probe");
    let extra = vec![(Some(step.clone()), Event::StepStart(probe.start.clone()))];
    let Ok(req) = request_for(&with(events, probe, extra), &step) else {
        return BTreeSet::new();
    };
    let parts = req.messages.into_iter().flat_map(|m| m.content);
    parts
        .filter_map(|p| match p {
            harness_log::Part::ToolResult { call, .. } => Some(call),
            _ => None,
        })
        .collect()
}

/// Completed turns that a summary may replace: every turn that closed
/// before the current one and is not already summarized, minus the most
/// recent `keep_turns`.
pub fn summarizable(events: &[SessionEvent], current: &TurnId, keep_turns: u32) -> Vec<TurnId> {
    let mut done = Vec::new();
    let mut summarized = BTreeSet::new();
    for e in events {
        match &e.event {
            Event::TurnEnd(t) if !matches!(t.stop, TurnStop::Rejected | TurnStop::Refused) => {
                if let Some(id) = &e.turn {
                    if id != current && !done.contains(id) {
                        done.push(id.clone());
                    }
                }
            }
            Event::Compacted(c) => {
                if let Some(s) = &c.summary {
                    summarized.extend(s.turns.iter().cloned());
                }
            }
            _ => {}
        }
    }
    let keep = done.len().saturating_sub(keep_turns as usize);
    done.into_iter()
        .take(keep)
        .filter(|t| !summarized.contains(t))
        .collect()
}

/// Decide what compaction the probed step needs, from the log: the
/// oracle of [`view_plan::plan_view`], which decides the same from a
/// view's numbers. Every estimate is the table estimate plus `cfg.bias`.
///
/// 1. At or under the trigger and the window, the request fits.
/// 2. Results shown in the request are trimmed oldest first, those of the
///    open turn's last reply left out, until the estimate is at or under
///    the low-water mark (and the window).
/// 3. Under the budget and the window, unless forced, the trims are the
///    plan. Otherwise a summary, when allowed, not turned off by two
///    strikes ([`guard`]) unless forced, and its own request fits:
///    of every completed turn but the newest `keep_turns`, or, against
///    the window, of as many more as it takes.
/// 4. Against the window without a summary, the oldest turns go behind
///    the fixed note one at a time, then the open turn's last results are
///    trimmed. What still does not fit is `TooLarge` with the smallest
///    estimate reached.
pub fn plan(events: &[SessionEvent], probe: &Probe, cfg: &Config) -> Plan {
    let estimate = |c: Option<&Compacted>| estimate(events, probe, c).saturating_add(cfg.bias);
    let before = estimate(None);
    if before <= cfg.trigger() && cfg.in_window(before) {
        return Plan::Fits { tokens: before };
    }
    let through = events.last().map(|e| e.seq).unwrap_or_default();
    let mut c = Compacted {
        through_seq: through,
        trimmed: Vec::new(),
        summary: None,
        tokens_before: before,
        tokens_after: before,
    };
    let trim = |call: CallId, len: u64| Trim {
        call,
        original_bytes: len,
        head_bytes: cfg.head_bytes,
        tail_bytes: cfg.tail_bytes,
    };
    let (early, late) = candidates(events, probe, cfg);
    let target = cfg
        .window()
        .map_or(cfg.low_water(), |w| w.min(cfg.low_water()));
    // Older page views first, to their head (rule 19.9).
    let views = pages::page_views(events, probe);
    for (call, len) in &views {
        if c.tokens_after <= target {
            break;
        }
        c.trimmed.push(Trim {
            call: call.clone(),
            original_bytes: *len,
            head_bytes: PAGE_HEAD_BYTES,
            tail_bytes: 0,
        });
        c.tokens_after = estimate(Some(&c));
    }
    let done: BTreeSet<CallId> = c.trimmed.iter().map(|t| t.call.clone()).collect();
    let fresh = |list: Vec<(CallId, u64)>| -> Vec<(CallId, u64)> {
        list.into_iter()
            .filter(|(k, _)| !done.contains(k))
            .collect()
    };
    let (early, late) = (fresh(early), fresh(late));
    for (call, len) in early {
        if c.tokens_after <= target {
            break;
        }
        c.trimmed.push(trim(call, len));
        c.tokens_after = estimate(Some(&c));
    }
    let over = !cfg.in_window(c.tokens_after);
    if !over && !cfg.force && c.tokens_after <= cfg.budget_tokens {
        return trims_or_fits(c, before);
    }
    let summarize = |turns: Vec<TurnId>, c: Compacted| Plan::Summarize {
        trim: (!c.trimmed.is_empty()).then_some(c),
        turns,
        tokens_before: before,
    };
    // A summary's own request carries the turns it reads: it has to fit.
    let room = cfg.summary_window();
    let fits =
        || room.is_none_or(|r| summary_request(events, probe, &c).saturating_add(cfg.bias) <= r);
    let guarded = cfg.force || !guard::summaries_off(guard::strikes(events));
    if cfg.summaries && guarded && fits() {
        if !over {
            let turns = summarizable(events, &probe.turn, cfg.keep_turns);
            if !turns.is_empty() {
                return summarize(turns, c);
            }
        } else {
            // Against the window, give up kept turns one at a time, with
            // the text the summary would carry in place.
            let window = cfg.window().unwrap_or_default();
            for keep in (0..=cfg.keep_turns).rev() {
                let turns = summarizable(events, &probe.turn, keep);
                if turns.is_empty() {
                    continue;
                }
                let mut after = c.clone();
                let carry = carry_for(events, &turns, cfg.keep_user_tokens, probe.rate);
                after.summary = Some(Summary {
                    text: "x".repeat(SUMMARY_BYTES),
                    turns: turns.clone(),
                    carry,
                });
                if estimate(Some(&after)) <= window {
                    return summarize(turns, c);
                }
            }
        }
    }
    let Some(window) = cfg.window().filter(|_| over) else {
        // The budget is soft: run the step as is.
        return trims_or_fits(c, before);
    };
    // No model step: leave out the oldest turns behind a fixed note, then
    // trim the open turn's last results.
    let mut smallest = c.tokens_after;
    let old = summarizable(events, &probe.turn, 0);
    for n in 1..=old.len() {
        c.summary = Some(Summary {
            text: NOT_SHOWN.into(),
            turns: old[..n].to_vec(),
            carry: Vec::new(),
        });
        c.tokens_after = estimate(Some(&c));
        smallest = smallest.min(c.tokens_after);
        if c.tokens_after <= window {
            return Plan::Compact(c);
        }
    }
    for (call, len) in late {
        c.trimmed.push(trim(call, len));
        c.tokens_after = estimate(Some(&c));
        smallest = smallest.min(c.tokens_after);
        if c.tokens_after <= window {
            return Plan::Compact(c);
        }
    }
    Plan::TooLarge {
        tokens: smallest,
        window,
    }
}

/// The trims, or nothing to record when there are none.
pub(crate) fn trims_or_fits(c: Compacted, before: u64) -> Plan {
    if c.trimmed.is_empty() {
        Plan::Fits { tokens: before }
    } else {
        Plan::Compact(c)
    }
}

/// A summary step's output limit, in tokens: the loop's summary step and
/// the room kept for it here are the same number.
pub const SUMMARY_TOKENS: u32 = 512;
/// The bytes a summary of that many tokens comes to, for the estimate.
pub(crate) const SUMMARY_BYTES: usize = 2048;
