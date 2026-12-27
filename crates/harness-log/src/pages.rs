// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Older views of a page: a page tool's result that a later view of the
//! same page replaced. Compaction trims them first, to their head
//! (`harness-compact` re-exports both items).

use harness_core::*;
use std::collections::BTreeSet;

/// Bytes kept from the start of an older page view when it is trimmed.
pub const PAGE_HEAD_BYTES: u64 = 160;

/// Whether an older page view of `len` bytes is worth trimming: its head
/// and the trim's note together are shorter than it.
pub fn worth_trimming(len: u64) -> bool {
    len > PAGE_HEAD_BYTES + 64
}

/// The page a result views: its meta's string `page`. A result with an
/// error views nothing.
fn page_of(r: &ToolResult) -> Option<&str> {
    if r.error.is_some() || r.outcome != ToolOutcome::Ok {
        return None;
    }
    r.meta.as_ref()?.get("page")?.as_str()
}

/// The calls whose results are older views of a page: results whose meta
/// has a string `page` and that are followed by a later result with the
/// same `page` whose outcome is ok. Oldest first.
pub fn older_page_views(events: &[SessionEvent]) -> Vec<CallId> {
    let mut later: BTreeSet<&str> = BTreeSet::new();
    let mut older = Vec::new();
    for e in events.iter().rev() {
        let Event::ToolResult(r) = &e.event else {
            continue;
        };
        if let Some(page) = page_of(r) {
            if !later.insert(page) {
                older.push(r.call.clone());
            }
        }
    }
    older.reverse();
    older
}
