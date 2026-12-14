// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! State a view derives from the log as it goes: the summary strikes in a
//! row at the end of the session's own events (the count
//! `harness_compact::guard::strikes` reads from the log).

use super::HistoryView;
use crate::history::NOT_SHOWN;
use harness_core::*;
use std::collections::BTreeSet;

/// The summary strikes of the newest session's events so far.
#[derive(Clone, Debug, Default)]
pub(super) struct Strikes {
    session: Option<SessionId>,
    summaries: BTreeSet<StepId>,
    count: u32,
    /// The newest summary step ended and no summary was recorded since.
    pending: bool,
}

impl Strikes {
    /// Takes one event, in log order.
    pub(super) fn take(&mut self, e: &SessionEvent) {
        if self.session.as_ref() != Some(&e.session) {
            *self = Strikes {
                session: Some(e.session.clone()),
                ..Strikes::default()
            };
        }
        match &e.event {
            Event::StepStart(s) if s.purpose == Purpose::Summary => {
                self.summaries.extend(e.step.clone());
            }
            Event::StepStart(s) if s.purpose == Purpose::Reply => self.pending = false,
            Event::StepEnd(_) if e.step.as_ref().is_some_and(|s| self.summaries.contains(s)) => {
                self.count += 1;
                self.pending = true;
            }
            Event::Compacted(c) => {
                let written = c.summary.as_ref().is_some_and(|s| s.text != NOT_SHOWN);
                if self.pending && written {
                    self.count -= 1;
                    self.pending = false;
                }
                let weak = c.tokens_after.saturating_mul(10) > c.tokens_before.saturating_mul(9);
                self.count = if weak { self.count + 1 } else { 0 };
            }
            _ => {}
        }
    }
}

impl HistoryView {
    /// Summary strikes in a row at the end of the newest session's own
    /// events: summary steps that left no model-written summary, and
    /// compactions that saved less than a tenth, since the last
    /// compaction that was neither.
    pub fn summary_strikes(&self) -> u32 {
        self.strikes.count
    }
}
