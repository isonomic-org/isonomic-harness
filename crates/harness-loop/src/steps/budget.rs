// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The compaction settings of a reply step: window, budget, low-water
//! mark, the trim rule, the typed text kept and whether summaries may run,
//! from the preset, the model's context, the profile's offer and the
//! summary guard, and the overflows the model server reported. Nothing
//! else computes them.

use crate::machine::Session;
use crate::*;
use harness_compact::guard::summaries_off;
use harness_core::offer::offer;

/// Why a plan compacts down to the low-water mark whatever the budget
/// says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Force {
    /// It does not.
    No,
    /// The model server found the last request too long.
    Overflow,
    /// The person asked for it, so a summary may run even after two that
    /// were not kept.
    Asked,
}

impl Session {
    /// The settings `harness_compact` plans the next reply step with.
    /// `summarized`: a summary step already ran in this turn. The window, budget and
    /// low-water mark shrink with the overflows of the resolved history:
    /// to 85 percent after one, to 70 after two.
    pub(crate) fn compaction_config(
        &self,
        turn: &TurnId,
        start: &StepStart,
        summarized: bool,
        force: Force,
    ) -> harness_compact::Config {
        let cfg = &self.cfg;
        let overflows = self.view.overflows();
        let preset = &cfg.preset.compaction;
        let profile = cfg.profile.as_ref();
        let offered = offer(profile, &cfg.preset.model.id, cfg.calls_tools);
        let rule = offered.trim(preset.trim_over_bytes, preset.head_bytes, preset.tail_bytes);
        harness_compact::Config {
            budget_tokens: cfg.budget_after(overflows),
            trim_over_bytes: rule.over_bytes,
            head_bytes: rule.head_bytes,
            tail_bytes: rule.tail_bytes,
            // Not after a summary step in this turn, nor after two
            // strikes (the plan checks the strikes again from the view).
            summaries: preset.summaries_allowed(profile)
                && !summarized
                && (force == Force::Asked || !summaries_off(self.view.summary_strikes())),
            keep_turns: preset.keep_turns,
            context_tokens: cfg.context_tokens,
            reply_tokens: cfg.reply_tokens(),
            low_water: cfg.low_water_after(overflows),
            keep_user_tokens: offered.keep_user_tokens,
            force: force != Force::No,
            window_percent: window_percent(overflows),
            bias: self.view.bias(turn, start),
        }
    }
}

/// The share of the window left after `overflows` context overflows.
pub(crate) fn window_percent(overflows: u32) -> u32 {
    match overflows {
        0 => 100,
        1 => 85,
        _ => 70,
    }
}
