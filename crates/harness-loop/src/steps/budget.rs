// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The compaction settings of a reply step: window, budget, low-water
//! mark, the trim rule, the typed text kept and whether summaries may run,
//! from the preset, the model's context, the profile's offer and the
//! summary guard. Nothing else computes them.

use crate::machine::Session;
use crate::*;
use harness_compact::guard::summaries_off;
use harness_core::offer::offer;

impl Session {
    /// The settings `harness_compact` plans the next reply step with.
    /// `summarized`: a summary step already ran in this turn.
    pub(crate) fn compaction_config(
        &self,
        turn: &TurnId,
        start: &StepStart,
        summarized: bool,
    ) -> harness_compact::Config {
        let cfg = &self.cfg;
        let preset = &cfg.preset.compaction;
        let profile = cfg.profile.as_ref();
        let offered = offer(profile, &cfg.preset.model.id, cfg.calls_tools);
        let rule = offered.trim(preset.trim_over_bytes, preset.head_bytes, preset.tail_bytes);
        harness_compact::Config {
            budget_tokens: cfg.budget_after(0),
            trim_over_bytes: rule.over_bytes,
            head_bytes: rule.head_bytes,
            tail_bytes: rule.tail_bytes,
            // Not after a summary step in this turn, nor after two
            // strikes (the plan checks the strikes again from the view).
            summaries: preset.summaries_allowed(profile)
                && !summarized
                && !summaries_off(self.view.summary_strikes()),
            keep_turns: preset.keep_turns,
            context_tokens: cfg.context_tokens,
            reply_tokens: cfg.reply_tokens(),
            low_water: cfg.low_water_after(0),
            keep_user_tokens: offered.keep_user_tokens,
            force: false,
            window_percent: 100,
            bias: self.view.bias(turn, start),
        }
    }
}
