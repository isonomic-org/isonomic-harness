// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The instruction files a log's context records placed (MEM-28, MEM-29).

use harness_core::notes::NotesEntry;
use harness_core::{Event, SessionEvent, SystemOrigin};

/// The last entry per (folder, directory) since the last summary
/// compaction, in the order each pair was first placed: what the
/// session's model still reads. A summary removed the rest, so every
/// current file is placed again after one.
pub fn recorded(events: &[SessionEvent]) -> Vec<NotesEntry> {
    let from = events
        .iter()
        .rposition(|e| matches!(&e.event, Event::Compacted(c) if c.summary.is_some()))
        .map_or(0, |at| at + 1);
    let mut out: Vec<NotesEntry> = Vec::new();
    for e in &events[from..] {
        let Event::System(s) = &e.event else { continue };
        if s.origin != SystemOrigin::Context {
            continue;
        }
        for entry in s.context.iter().flat_map(|c| &c.instructions) {
            match out.iter_mut().find(|o| o.key() == entry.key()) {
                Some(o) => *o = entry.clone(),
                None => out.push(entry.clone()),
            }
        }
    }
    out
}
