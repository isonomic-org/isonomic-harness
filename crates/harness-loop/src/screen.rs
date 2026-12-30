// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen part of a turn's context (`docs/kits-senses.md`): the part
//! the host prepared, written in its two-line form when the model still
//! sees the same screen, or the line of a glance that failed. The text
//! goes in the context record's text; the record keeps the note without
//! it. Its flags are set where every event's are (`flags`).

use harness_core::screen::last_screen_hash;
use harness_core::{Event, RequestContext, SessionEvent, SystemOrigin, TurnId};

/// When the note's hash equals the newest screen part the model still
/// sees, swap in the two-line form and set `unchanged`. Not when a
/// compaction is due before the reply (`marked`), nor when that part's
/// turn is older than the `keep` turns a compaction keeps: a summary
/// could fold it away while the two lines stay.
pub(crate) fn settle(
    given: &mut RequestContext,
    live: &[SessionEvent],
    now: Option<&TurnId>,
    keep: u32,
    marked: bool,
) {
    let Some(note) = given.screen.as_deref_mut() else {
        return;
    };
    if marked || !last_screen_hash(live).is_some_and(|h| h == note.hash) || !recent(live, now, keep)
    {
        return;
    }
    note.text = note.unchanged_text();
    note.unchanged = true;
    note.bytes = note.text.len() as u32;
}

/// Whether the newest screen part written in full is in one of the last
/// `keep` turns before the turn `now`: two lines point back to it, never
/// to other two lines.
fn recent(live: &[SessionEvent], now: Option<&TurnId>, keep: u32) -> bool {
    let full = |e: &SessionEvent| match &e.event {
        Event::System(s) if s.origin == SystemOrigin::Context => {
            let note = s.context.as_ref().and_then(|c| c.screen.as_deref());
            note.is_some_and(|n| !n.unchanged)
        }
        _ => false,
    };
    let Some(at) = live.iter().rposition(full) else {
        return false;
    };
    // The record is written as its turn opens, so the turns are counted
    // from it on.
    let mut turns: Vec<&TurnId> = Vec::new();
    for t in live[at..].iter().filter_map(|e| e.turn.as_ref()) {
        if Some(t) != now && !turns.contains(&t) {
            turns.push(t);
        }
    }
    !turns.is_empty() && turns.len() <= keep as usize
}

/// The text the screen adds to the context: the part, or the line of a
/// glance that failed.
pub(crate) fn text(given: &RequestContext) -> Option<&str> {
    match &given.screen {
        Some(note) => Some(note.text.as_str()),
        None => given.screen_line.as_deref(),
    }
}

/// What of the screen the record keeps: the note without its text, the
/// reason a glance was skipped, the code of one that failed.
pub(crate) fn kept(given: &RequestContext) -> Option<RequestContext> {
    let mut kept = RequestContext {
        screen: given.screen.clone(),
        screen_skipped: given.screen_skipped.clone(),
        screen_failed: given.screen_failed.clone(),
        ..Default::default()
    };
    blank(&mut kept);
    let any = kept.screen.is_some() || kept.screen_skipped.is_some();
    (any || kept.screen_failed.is_some()).then_some(kept)
}

/// Take the text out of a record: it is in the record's text already.
pub(crate) fn blank(kept: &mut RequestContext) {
    if let Some(note) = kept.screen.as_deref_mut() {
        note.text = String::new();
    }
    kept.screen_line = None;
}
