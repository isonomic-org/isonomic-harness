// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Lists across compaction: a summary keeps the open to-do items and the
//! current plan step, as code writes them; the summarising model never
//! sees or writes the block.

use harness_core::lists::open_items;
use harness_core::SessionEvent;

/// `summary` followed by a blank line, the line `Open items:` and the block
/// of `harness_core::lists::open_items(events, max_chars)`; `summary`
/// unchanged when nothing is open.
pub fn with_open_items(summary: &str, events: &[SessionEvent], max_chars: usize) -> String {
    match open_items(events, max_chars) {
        Some(block) => format!("{summary}\n\nOpen items:\n{block}"),
        None => summary.to_owned(),
    }
}
