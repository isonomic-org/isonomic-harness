// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A compaction the person asked for. It is not done at once: the session
//! is marked, and the plan of its next reply step compacts down to the
//! low-water mark, whatever the budget says. The mark is not logged, so
//! an unload loses it; the compaction itself is an ordinary `compacted`
//! event.

use crate::machine::Session;
use crate::steps::Force;
use crate::*;
use harness_compact::{expected_after, Probe};

impl Session {
    /// `Input::Compact`: refused in a turn, and when there is nothing to
    /// gain.
    pub(crate) fn compact(&mut self) {
        if self.turn.is_some() {
            return self.out.push(Output::Refused(Refusal::Busy));
        }
        let start = self.reply_start();
        let probe = Probe {
            rate: self.view.options().rate,
            session: self.id.clone(),
            turn: TurnId::from(""),
            start,
        };
        let cfg = self.compaction_config(&probe.turn, &probe.start, false, Force::Asked);
        let tokens_now = self.view.estimate(&probe.turn, &probe.start);
        let small = tokens_now.saturating_mul(4) < cfg.budget_tokens;
        if self.view.done_turns().len() < 2 || small {
            return self.out.push(Output::Refused(Refusal::NothingToCompact));
        }
        let tokens_expected = expected_after(&self.view, &probe, &cfg);
        if tokens_expected >= tokens_now {
            return self.out.push(Output::Refused(Refusal::NothingToCompact));
        }
        self.compact_mark = true;
        let accepted = Report::CompactAccepted {
            tokens_now,
            tokens_expected,
        };
        self.out.push(Output::Report(accepted));
    }
}
