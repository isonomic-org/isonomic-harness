// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The compaction settings of a reply step: window, budget, low-water
//! mark, the trim rule and the typed text kept, from the preset, the
//! model's context and the profile's offer. Nothing else computes them.

use crate::machine::Session;
use crate::*;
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
            summaries: preset.summaries_allowed(profile) && !summarized,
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
