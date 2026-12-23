// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The summary guard: which summary replies are kept, and when summary
//! steps stop for a session.
//!
//! A summary reply is kept only when it is a whole text that makes the
//! next request smaller. A summary step that leaves no model-written
//! summary behind, and a compaction that saves less than a tenth, are
//! strikes; with two in a row summary steps are off until a compaction
//! that is not a strike is written. [`strikes`] reads the strikes from
//! the log; `HistoryView::summary_strikes` keeps the same count event by
//! event.

use crate::NOT_SHOWN;
use harness_core::*;
use std::collections::BTreeSet;

/// Why a summary reply is not used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Discard {
    /// The step failed, was refused or was cancelled.
    Failed,
    /// The reply stopped at the output limit.
    Cut,
    /// No text after trimming white space.
    Empty,
    /// The reply held a tool call.
    Call,
    /// The estimate with the summary is not lower than without it.
    NotSmaller,
}

/// What to do with a summary reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Record it.
    Keep,
    /// Drop it and plan again with summaries off.
    Discard(Discard),
}

/// The facts of a summary reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SummaryReply<'a> {
    /// The reply's text blocks joined by a newline.
    pub text: &'a str,
    /// The reply stopped at the output limit.
    pub cut: bool,
    /// The reply held at least one tool call.
    pub called: bool,
    /// The estimate of the reply request with the summarised turns shown
    /// whole (trims applied).
    pub tokens_without: u64,
    /// The estimate with the summary and the carried text in place.
    pub tokens_with: u64,
}

/// Whether a summary reply is kept, tested in the order Cut, Call, Empty,
/// NotSmaller. A failed, refused or cancelled step is `Discard(Failed)`
/// before it has a reply to judge.
pub fn judge_summary(reply: &SummaryReply<'_>) -> Verdict {
    let discard = if reply.cut {
        Discard::Cut
    } else if reply.called {
        Discard::Call
    } else if reply.text.trim().is_empty() {
        Discard::Empty
    } else if reply.tokens_with >= reply.tokens_without {
        Discard::NotSmaller
    } else {
        return Verdict::Keep;
    };
    Verdict::Discard(discard)
}

/// Whether a `compacted` event is a strike: it saved less than a tenth.
pub fn weak(c: &Compacted) -> bool {
    c.tokens_after.saturating_mul(10) > c.tokens_before.saturating_mul(9)
}

/// Whether a `compacted` event records a summary a model wrote.
pub fn model_summary(c: &Compacted) -> bool {
    c.summary.as_ref().is_some_and(|s| s.text != NOT_SHOWN)
}

/// Summary strikes in a row at the end of `events`, the session's own
/// events only (a fork child starts at 0). A strike is a summary step
/// that ended with no `compacted` event carrying a model-written summary
/// after its `step.end` and before the next reply `step.start`, or a
/// `compacted` event that saved less than a tenth. A `compacted` event
/// that is not a strike ends the count. The log oracle of
/// `HistoryView::summary_strikes`.
pub fn strikes(events: &[SessionEvent]) -> u32 {
    let Some(own) = events.last().map(|e| e.session.clone()) else {
        return 0;
    };
    let mut summaries = BTreeSet::new();
    // Strikes so far, and whether the newest summary step ended with no
    // summary recorded since (it counts until one is).
    let (mut count, mut pending) = (0u32, false);
    for e in events.iter().filter(|e| e.session == own) {
        match &e.event {
            Event::StepStart(s) => match s.purpose {
                Purpose::Summary => {
                    summaries.extend(e.step.clone());
                }
                Purpose::Reply => pending = false,
                _ => {}
            },
            Event::StepEnd(_) if e.step.as_ref().is_some_and(|s| summaries.contains(s)) => {
                count += 1;
                pending = true;
            }
            Event::Compacted(c) => {
                if pending && model_summary(c) {
                    count -= 1;
                    pending = false;
                }
                count = if weak(c) { count + 1 } else { 0 };
            }
            _ => {}
        }
    }
    count
}

/// True when summary steps are off for the session: two strikes.
pub fn summaries_off(strikes: u32) -> bool {
    strikes >= 2
}
