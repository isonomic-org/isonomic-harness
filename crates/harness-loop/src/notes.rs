// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Instruction files in the context record (MEM-24, MEM-28): what the
//! host loaded this turn, compared with what the log last placed per
//! folder and directory. New files are placed under their heading,
//! changed ones under the changed heading, and ones gone after having
//! been shown say they no longer apply. A change is a new record, never
//! a rewrite of an old one.

use harness_core::notes::{changed_heading, gone_line, heading, FolderNotes, NotesEntry};
use harness_core::SessionEvent;

/// The sections to append to the context text, and the entries the
/// record lists.
pub(crate) fn sections(
    events: &[SessionEvent],
    now: &[FolderNotes],
) -> (Vec<String>, Vec<NotesEntry>) {
    let last = harness_log::notes::recorded(events);
    let (mut parts, mut entries) = (Vec::new(), Vec::new());
    let gone = |e: &NotesEntry| NotesEntry {
        shown: 0,
        hash: String::new(),
        ..e.clone()
    };
    for n in now {
        let e = &n.entry;
        let before = last.iter().find(|p| p.key() == e.key());
        match before {
            Some(p) if p.hash == e.hash => continue,
            Some(p) if p.shown > 0 && e.shown == 0 => {
                parts.push(gone_line(&e.folder, &e.dir));
                entries.push(gone(e));
                continue;
            }
            Some(p) if p.shown > 0 => {
                parts.push(format!(
                    "{}\n{}",
                    changed_heading(&e.folder, &e.dir),
                    n.text
                ));
            }
            _ if !n.text.is_empty() => {
                parts.push(format!("{}\n{}", heading(&e.folder, &e.dir), n.text));
            }
            _ => {}
        }
        entries.push(e.clone());
    }
    for p in last.iter().filter(|p| p.shown > 0) {
        if !now.iter().any(|n| n.entry.key() == p.key()) {
            parts.push(gone_line(&p.folder, &p.dir));
            entries.push(NotesEntry {
                name: String::new(),
                bytes: 0,
                ..gone(p)
            });
        }
    }
    (parts, entries)
}
