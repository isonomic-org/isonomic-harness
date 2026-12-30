// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Finding saved memories by words. An entry matches when each query
//! word is one of its words (folded, whole words); the most occurrences
//! come first, then the most recently used, then the newest id. A
//! meaning-based ranker can replace this behind the same call.

use crate::{Memory, QUERY_WORDS};
use harness_core::text::words;
use harness_core::MemoryId;
use std::cmp::Reverse;

/// The words of a query that count: its first [`QUERY_WORDS`].
pub fn query_words(query: &str) -> Vec<String> {
    let mut w = words(query);
    w.truncate(QUERY_WORDS);
    w
}

/// How an id orders: by its number, then as text.
pub fn id_order(id: &MemoryId) -> (u64, String) {
    let n = id.as_str().rsplit('_').next().and_then(|n| n.parse().ok());
    (n.unwrap_or(0), id.as_str().to_owned())
}

/// The ids of the entries that hold every word of `query`, most word
/// occurrences first, then most recently used, then highest id; at most
/// `limit`. The second value counts the matches left out.
pub fn rank(entries: &[Memory], query: &str, limit: usize) -> (Vec<MemoryId>, usize) {
    let want = query_words(query);
    if want.is_empty() {
        return (Vec::new(), 0);
    }
    let mut found: Vec<(usize, &Memory)> = entries
        .iter()
        .filter_map(|m| {
            let have = words(&m.text);
            let counts: Vec<usize> = want
                .iter()
                .map(|w| have.iter().filter(|h| *h == w).count())
                .collect();
            counts
                .iter()
                .all(|c| *c > 0)
                .then(|| (counts.iter().sum(), m))
        })
        .collect();
    found.sort_by_key(|(n, m)| {
        (
            Reverse(*n),
            Reverse(m.used),
            Reverse(id_order(&m.reference.id)),
        )
    });
    let more = found.len().saturating_sub(limit);
    let ids = found
        .into_iter()
        .take(limit)
        .map(|(_, m)| m.reference.id.clone())
        .collect();
    (ids, more)
}
