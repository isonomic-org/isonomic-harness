// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sessions a restart interrupted (`docs/agents.md`): the list the app
//! shows after a start, from each session's log. The harness resumes
//! nothing by itself.

use harness_core::*;

/// The turn ends of `events`, with the cause of each turn's start.
fn ends(events: &[SessionEvent]) -> Vec<(Cause, TurnStop)> {
    let mut cause = Cause::User;
    let mut out = Vec::new();
    for e in events {
        match &e.event {
            Event::TurnStart(t) => cause = t.cause.clone(),
            Event::TurnEnd(t) => out.push((cause.clone(), t.stop.clone())),
            _ => {}
        }
    }
    out
}

/// Whether the log's last turn ended `interrupted` and no turn has opened
/// since.
pub(crate) fn interrupted(events: &[SessionEvent]) -> bool {
    let last = events.iter().rev().find_map(|e| match &e.event {
        Event::TurnStart(_) => Some(None),
        Event::TurnEnd(t) => Some(Some(&t.stop)),
        _ => None,
    });
    matches!(last, Some(Some(TurnStop::Interrupted)))
}

/// Whether the last two turns both ended `interrupted` and the later one
/// was opened by a continue: a restart cut the same work short twice.
pub fn repeated(events: &[SessionEvent]) -> bool {
    let ends = ends(events);
    match ends.as_slice() {
        [.., (_, TurnStop::Interrupted), (Cause::Continue, TurnStop::Interrupted)] => {
            interrupted(events)
        }
        _ => false,
    }
}
