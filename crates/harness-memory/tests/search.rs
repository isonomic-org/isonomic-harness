// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Search as `memory_search` ranks it: every word, ignoring case and
//! marks, most occurrences first, then the most recently used.

use harness_core::*;
use harness_memory::contract::wait;
use harness_memory::find::rank;
use harness_memory::*;

fn saved(s: &FakeMemoryStore, text: &str) -> MemoryId {
    let w = Write::new(Place::user(), text, 0);
    wait(s.save(w)).unwrap().memory.reference.id
}

#[test]
fn search_needs_every_word_ignoring_case_and_marks() {
    let s = FakeMemoryStore::new();
    let one = saved(&s, "Prefers cafe meetings on Fridays");
    saved(&s, "Prefers cafe lunches");
    let all = wait(s.list(&Place::user()));
    let (ids, more) = rank(&all, "CAFÉ fridays", SEARCH_LIMIT);
    assert_eq!((ids, more), (vec![one], 0));
}

#[test]
fn search_orders_by_occurrences_then_recency() {
    let s = FakeMemoryStore::new();
    let ids = [
        saved(&s, "tea tea tea"),
        saved(&s, "tea"),
        saved(&s, "tea tea"),
    ];
    for (id, at) in ids.iter().zip([100, 300, 200]) {
        wait(s.touch(std::slice::from_ref(id), at));
    }
    let all = wait(s.list(&Place::user()));
    let (got, _) = rank(&all, "tea", SEARCH_LIMIT);
    assert_eq!(got, [ids[0].clone(), ids[2].clone(), ids[1].clone()]);
}

#[test]
fn matches_past_the_limit_are_counted() {
    let s = FakeMemoryStore::new();
    for n in 0..7 {
        saved(&s, &format!("Likes tea number {n}"));
    }
    let all = wait(s.list(&Place::user()));
    let (got, more) = rank(&all, "tea", SEARCH_LIMIT);
    assert_eq!((got.len(), more), (5, 2));
}
