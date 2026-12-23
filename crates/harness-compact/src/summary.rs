// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The summary step's own request, and the `compacted` event that records
//! a summary the loop keeps.

use crate::{estimate, with, Probe};
use harness_core::*;
use harness_log::history::request_for;

/// The estimate for the summary step's own request, after `trims`.
pub(crate) fn summary_request(events: &[SessionEvent], probe: &Probe, trims: &Compacted) -> u64 {
    let step = StepId::from("probe");
    let start = StepStart {
        purpose: Purpose::Summary,
        ..probe.start.clone()
    };
    let mut extra = Vec::new();
    if !trims.trimmed.is_empty() {
        extra.push((None, Event::Compacted(trims.clone())));
    }
    extra.push((Some(step.clone()), Event::StepStart(start)));
    request_for(&with(events, probe, extra), &step)
        .map(|r| r.estimate_with(probe.rate))
        .unwrap_or(u64::MAX)
}

/// The `compacted` event that records a finished summary step, with no
/// carried text.
#[deprecated(note = "use summarized_carrying, which records the carried turns")]
pub fn summarized(
    events: &[SessionEvent],
    probe: &Probe,
    turns: Vec<TurnId>,
    text: String,
    tokens_before: u64,
) -> Compacted {
    summarized_carrying(events, probe, turns, Vec::new(), text, tokens_before)
}

/// The `compacted` event that records a finished summary step. `events`
/// includes the summary step; `turns` are every turn the summary stands
/// for, earlier summarised turns included; `carry` comes from
/// `harness_log::history::carry_for` with `Config.keep_user_tokens`;
/// `tokens_before` comes from the plan. `tokens_after` is the table
/// estimate of the probed reply request with the summary and the carried
/// text in place.
pub fn summarized_carrying(
    events: &[SessionEvent],
    probe: &Probe,
    turns: Vec<TurnId>,
    carry: Vec<TurnId>,
    text: String,
    tokens_before: u64,
) -> Compacted {
    let mut c = Compacted {
        through_seq: events.last().map(|e| e.seq).unwrap_or_default(),
        trimmed: Vec::new(),
        summary: Some(Summary { text, turns, carry }),
        tokens_before,
        tokens_after: 0,
    };
    c.tokens_after = estimate(events, probe, Some(&c));
    c
}
