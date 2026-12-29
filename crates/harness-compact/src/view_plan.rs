// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The plan from a view's numbers.
//!
//! [`plan_view`] makes the decisions of [`crate::plan`] step for step,
//! with every estimate taken from the session's
//! [`HistoryView`](harness_log::view::HistoryView): the table estimate of
//! the probed request, what each trim saves and what a summary or the
//! fixed note would take away. It reads no event and builds no request,
//! so planning a step costs the same on a long thread as on a short one.

use crate::guard::summaries_off;
use crate::{trims_or_fits, Config, Plan, Probe, NOT_SHOWN, SUMMARY_BYTES};
use harness_core::offer::TrimRule;
use harness_core::*;
use harness_log::view::{HistoryView, TrimCandidate, Weigh};

/// The plan for the step `probe` describes, from the view's numbers.
/// Equal to `plan(events, probe, cfg)` for the events the view was built
/// from.
pub fn plan_view(view: &HistoryView, probe: &Probe, cfg: &Config) -> Plan {
    let rule = TrimRule {
        over_bytes: cfg.trim_over_bytes,
        head_bytes: cfg.head_bytes,
        tail_bytes: cfg.tail_bytes,
    };
    let reply = |trims: &[TrimCandidate], summary: Option<&Summary>| {
        let w = Weigh {
            turn: &probe.turn,
            start: &probe.start,
            rule,
            trims,
            summary,
            summary_step: false,
        };
        view.weigh(&w).saturating_add(cfg.bias)
    };
    let before = view
        .table_estimate(&probe.turn, &probe.start)
        .saturating_add(cfg.bias);
    if before <= cfg.trigger() && cfg.in_window(before) {
        return Plan::Fits { tokens: before };
    }
    let (early, late) = view.candidates(rule, &probe.turn);
    let mut chosen: Vec<TrimCandidate> = Vec::new();
    let mut after = before;
    let target = cfg
        .window()
        .map_or(cfg.low_water(), |w| w.min(cfg.low_water()));
    // Older page views first, to their head (rule 19.9).
    for cand in view.page_views() {
        if after <= target {
            break;
        }
        chosen.push(cand);
        after = reply(&chosen, None);
    }
    let fresh = |list: Vec<TrimCandidate>, chosen: &[TrimCandidate]| -> Vec<TrimCandidate> {
        let taken = |c: &TrimCandidate| chosen.iter().any(|t| t.call == c.call);
        list.into_iter().filter(|c| !taken(c)).collect()
    };
    let (early, late) = (fresh(early, &chosen), fresh(late, &chosen));
    for cand in early {
        if after <= target {
            break;
        }
        chosen.push(cand);
        after = reply(&chosen, None);
    }
    let compacted = |chosen: &[TrimCandidate], summary: Option<Summary>, after: u64| Compacted {
        through_seq: view.last_seq(),
        trimmed: chosen.iter().map(trim).collect(),
        summary,
        tokens_before: before,
        tokens_after: after,
    };
    let over = !cfg.in_window(after);
    if !over && !cfg.force && after <= cfg.budget_tokens {
        return trims_or_fits(compacted(&chosen, None, after), before);
    }
    let summarize = |turns: Vec<TurnId>| Plan::Summarize {
        trim: (!chosen.is_empty()).then(|| compacted(&chosen, None, after)),
        turns,
        tokens_before: before,
    };
    let room = cfg.summary_window();
    let fits = || {
        let w = Weigh {
            turn: &probe.turn,
            start: &probe.start,
            rule,
            trims: &chosen,
            summary: None,
            summary_step: true,
        };
        room.is_none_or(|r| view.weigh(&w).saturating_add(cfg.bias) <= r)
    };
    let guarded = cfg.force || !summaries_off(view.summary_strikes());
    if cfg.summaries && guarded && fits() {
        if !over {
            let turns = view.summarizable(&probe.turn, cfg.keep_turns);
            if !turns.is_empty() {
                return summarize(turns);
            }
        } else {
            let window = cfg.window().unwrap_or_default();
            for keep in (0..=cfg.keep_turns).rev() {
                let turns = view.summarizable(&probe.turn, keep);
                if turns.is_empty() {
                    continue;
                }
                let summary = Summary {
                    text: "x".repeat(SUMMARY_BYTES),
                    carry: view.carry_for(&turns, cfg.keep_user_tokens),
                    turns: turns.clone(),
                };
                if reply(&chosen, Some(&summary)) <= window {
                    return summarize(turns);
                }
            }
        }
    }
    let Some(window) = cfg.window().filter(|_| over) else {
        return trims_or_fits(compacted(&chosen, None, after), before);
    };
    let mut smallest = after;
    let old = view.summarizable(&probe.turn, 0);
    let mut note = None;
    for n in 1..=old.len() {
        let summary = Summary {
            text: NOT_SHOWN.into(),
            turns: old[..n].to_vec(),
            carry: Vec::new(),
        };
        after = reply(&chosen, Some(&summary));
        smallest = smallest.min(after);
        if after <= window {
            return Plan::Compact(compacted(&chosen, Some(summary), after));
        }
        note = Some(summary);
    }
    for cand in late {
        chosen.push(cand);
        after = reply(&chosen, note.as_ref());
        smallest = smallest.min(after);
        if after <= window {
            return Plan::Compact(compacted(&chosen, note, after));
        }
    }
    Plan::TooLarge {
        tokens: smallest,
        window,
    }
}

/// The estimate expected after the compaction [`plan_view`] plans, in
/// tokens, with nothing written: the plan's own number, or for a summary
/// the estimate with one of the full length in place.
pub fn expected_after(view: &HistoryView, probe: &Probe, cfg: &Config) -> u64 {
    let (trims, turns) = match plan_view(view, probe, cfg) {
        Plan::Fits { tokens } | Plan::TooLarge { tokens, .. } => return tokens,
        Plan::Compact(c) => return c.tokens_after,
        Plan::Summarize { trim, turns, .. } => (trim.map_or(Vec::new(), |c| c.trimmed), turns),
    };
    let rule = TrimRule {
        over_bytes: cfg.trim_over_bytes,
        head_bytes: cfg.head_bytes,
        tail_bytes: cfg.tail_bytes,
    };
    let (early, late) = view.candidates(rule, &probe.turn);
    let views = view.page_views();
    let rest = early
        .into_iter()
        .chain(late)
        .filter(|c| chosen_not(&views, c));
    let mut chosen: Vec<TrimCandidate> = rest.collect();
    chosen.splice(0..0, views);
    chosen.retain(|c| trims.iter().any(|t| t.call == c.call));
    let summary = Summary {
        text: "x".repeat(SUMMARY_BYTES),
        carry: view.carry_for(&turns, cfg.keep_user_tokens),
        turns,
    };
    let w = Weigh {
        turn: &probe.turn,
        start: &probe.start,
        rule,
        trims: &chosen,
        summary: Some(&summary),
        summary_step: false,
    };
    view.weigh(&w).saturating_add(cfg.bias)
}

fn trim(t: &TrimCandidate) -> Trim {
    Trim {
        call: t.call.to_owned(),
        original_bytes: t.original_bytes,
        head_bytes: t.head_bytes,
        tail_bytes: t.tail_bytes,
    }
}

fn chosen_not(chosen: &[TrimCandidate], c: &TrimCandidate) -> bool {
    !chosen.iter().any(|t| t.call == c.call)
}
