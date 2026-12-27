// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The breaker: denials in a row inside one turn. At the third the model
//! is told to stop trying variations; from the sixth nothing more is
//! asked in the turn. A call that runs resets the count; a timeout or a
//! cancel changes nothing. Only result text is affected.

use harness_core::{Basis, Event, SessionEvent, ToolOutcome};
use std::collections::BTreeMap;

/// Denials in a row after which the model is told to stop.
pub const STOP_AT: u32 = 3;
/// Denials in a row after which nothing more is asked in the turn.
pub const BLOCK_AT: u32 = 6;
/// Added to the third denied result.
pub const STOP_TEXT: &str = "Three actions in a row were not allowed. Stop trying variations. Tell the person what you need and why.";
/// The result of a call that is not asked.
pub const BLOCK_TEXT: &str = "Not asked: too many refused actions in this turn.";

/// Counts denials in a row inside one turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Breaker {
    run: u32,
}

impl Breaker {
    /// Note a finished call. A denial by the person, a rule or the
    /// unattended rule counts; a call that ran resets; a timeout or a
    /// cancel changes nothing. Returns the text to add, if any.
    pub fn note(
        &mut self,
        outcome: &ToolOutcome,
        basis: Option<&Basis>,
        ran: bool,
    ) -> Option<&'static str> {
        if ran {
            self.run = 0;
            return None;
        }
        let waited_out = matches!(basis, Some(Basis::Timeout | Basis::Cancelled));
        if *outcome != ToolOutcome::Denied || waited_out {
            return None;
        }
        self.run += 1;
        (self.run == STOP_AT).then_some(STOP_TEXT)
    }

    /// Whether a call that would ask is refused without asking.
    pub fn blocks(&self) -> bool {
        self.run >= BLOCK_AT
    }

    /// Denials in a row so far.
    pub fn run(&self) -> u32 {
        self.run
    }

    /// The breaker of a turn rebuilt from its events.
    pub fn rebuild(turn: &[SessionEvent]) -> Self {
        let mut asked: BTreeMap<_, _> = BTreeMap::new();
        let mut basis: BTreeMap<_, _> = BTreeMap::new();
        let mut b = Breaker::default();
        for e in turn {
            match &e.event {
                Event::ApprovalRequest(r) => {
                    let calls = r.call.iter().chain(&r.calls);
                    for c in calls {
                        asked.insert(c.clone(), r.approval.clone());
                    }
                }
                Event::ApprovalDecision(d) => {
                    basis.insert(d.approval.clone(), d.basis.clone());
                }
                Event::ToolResult(r) => {
                    let how = asked.get(&r.call).and_then(|a| basis.get(a));
                    b.note(&r.outcome, how, r.duration_ms.is_some());
                }
                _ => {}
            }
        }
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-PRM-27-1
    #[test]
    fn three_denials_say_stop_and_six_block() {
        let mut b = Breaker::default();
        let denied = ToolOutcome::Denied;
        assert_eq!(b.note(&denied, Some(&Basis::User), false), None);
        assert_eq!(b.note(&denied, None, false), None);
        assert_eq!(b.note(&denied, Some(&Basis::User), false), Some(STOP_TEXT));
        assert!(!b.blocks());
        for _ in 0..3 {
            assert_eq!(b.note(&denied, None, false), None);
        }
        assert!(b.blocks());
        assert_eq!(b.run(), 6);
        b.note(&ToolOutcome::Ok, None, true);
        assert_eq!(b.run(), 0);
    }

    // T-PRM-27-2
    #[test]
    fn timeouts_cancels_and_errors_change_nothing() {
        let mut b = Breaker::default();
        b.note(&ToolOutcome::Denied, None, false);
        b.note(&ToolOutcome::Denied, Some(&Basis::Timeout), false);
        b.note(&ToolOutcome::Denied, Some(&Basis::Cancelled), false);
        b.note(&ToolOutcome::Error, None, false);
        b.note(&ToolOutcome::Timeout, None, false);
        assert_eq!(b.run(), 1);
        b.note(&ToolOutcome::Error, None, true);
        assert_eq!(b.run(), 0, "a call that ran resets, whatever its outcome");
    }
}
