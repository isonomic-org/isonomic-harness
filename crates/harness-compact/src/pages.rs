// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Older views of a page: a page tool's result that a later view of the
//! same page replaced. Compaction trims them first, to their head.

use crate::Probe;
use harness_core::*;
use std::collections::{BTreeMap, BTreeSet};

pub use harness_log::pages::{older_page_views, PAGE_HEAD_BYTES};

/// The older page views a plan may trim, oldest first: shown in the
/// probed request, not trimmed yet, and longer than the head they keep
/// and the trim's note.
pub(crate) fn page_views(events: &[SessionEvent], probe: &Probe) -> Vec<(CallId, u64)> {
    let older = older_page_views(events);
    let shown = crate::shown_results(events, probe);
    let mut trimmed = BTreeSet::new();
    let mut lens = BTreeMap::new();
    for e in events {
        match &e.event {
            Event::Compacted(c) => trimmed.extend(c.trimmed.iter().map(|t| t.call.clone())),
            Event::ToolResult(r) => {
                lens.insert(r.call.clone(), crate::result_text(&r.content).len() as u64);
            }
            _ => {}
        }
    }
    older
        .into_iter()
        .filter(|k| shown.contains(k) && !trimmed.contains(k))
        .filter_map(|k| lens.get(&k).map(|n| (k, *n)))
        .filter(|(_, n)| harness_log::pages::worth_trimming(*n))
        .collect()
}
