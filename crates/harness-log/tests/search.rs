// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Searching stored sessions: the search cases of the store suite on
//! the in-memory store, and a store that forgets the owner failing them
//! by the case that names the rule.

use harness_core::contract::wait;
use harness_core::search::{SessionHits, SessionQuery};
use harness_core::*;
use harness_log::store::contract;
use harness_log::*;

// T-MEM-16-1
#[test]
fn search_never_returns_another_owners_event() {
    contract::run_case(
        "search_never_returns_another_owners_event",
        &MemoryStore::new(),
    );
    let failed = contract::failures(IgnoresOwner::default);
    let names: Vec<&str> = failed.iter().map(|(n, _)| *n).collect();
    assert!(
        names.contains(&"search_never_returns_another_owners_event"),
        "{failed:?}"
    );
}

// T-MEM-16-4
#[test]
fn forks_of_one_parent_count_once() {
    contract::run_case("forks_of_one_parent_count_once", &MemoryStore::new());
}

// T-MEM-19-2
#[test]
fn tool_result_text_is_never_found() {
    contract::run_case("tool_result_text_is_never_found", &MemoryStore::new());
}

// T-MEM-19-3
#[test]
fn purged_session_is_gone_at_once() {
    contract::run_case("purged_session_is_gone_at_once", &MemoryStore::new());
}

#[test]
fn the_memory_store_passes_the_suite() {
    let tally = contract::tally(MemoryStore::new);
    assert_eq!(tally.ran, contract::CASES);
    contract::run(MemoryStore::new);
}

/// A store whose search forgets whose sessions it reads: the canary.
#[derive(Default)]
struct IgnoresOwner {
    inner: MemoryStore,
}

impl SessionStore for IgnoresOwner {
    fn append<'a>(
        &'a self,
        s: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> future::BoxFuture<'a, Result<(), StoreError>> {
        self.inner.append(s, events)
    }
    fn read<'a>(
        &'a self,
        s: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> future::BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
        self.inner.read(s, after, limit)
    }
    fn put_meta<'a>(&'a self, m: &'a SessionMeta) -> future::BoxFuture<'a, Result<(), StoreError>> {
        self.inner.put_meta(m)
    }
    fn get_meta<'a>(
        &'a self,
        s: &'a SessionId,
    ) -> future::BoxFuture<'a, Result<Option<SessionMeta>, StoreError>> {
        self.inner.get_meta(s)
    }
    fn list_meta<'a>(
        &'a self,
        owner: Option<&'a AppId>,
        after: Option<&'a SessionId>,
        limit: usize,
    ) -> future::BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
        self.inner.list_meta(owner, after, limit)
    }
    fn purge<'a>(&'a self, s: &'a [SessionId]) -> future::BoxFuture<'a, Result<u64, StoreError>> {
        self.inner.purge(s)
    }
    fn search<'a>(
        &'a self,
        q: &'a SessionQuery,
    ) -> future::BoxFuture<'a, Result<SessionHits, StoreError>> {
        let mut q = q.clone();
        q.owner = None;
        future::ready(wait(self.inner.search(&q)))
    }
}
