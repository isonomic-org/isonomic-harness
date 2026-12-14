// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session store suite on the in-memory store, and a store that
//! takes a gap failing it by the case that names the rule.

use harness_core::*;
use harness_log::store::contract;
use harness_log::*;
use std::sync::Mutex;

// T-RUN-28-2
#[test]
fn store_rejects_seq_gap() {
    contract::run_case("gap_is_refused_and_nothing_is_written", &MemoryStore::new());
    // The same, by hand: seq 1 to 40 stored, then 42 and 43.
    let store = MemoryStore::new();
    let s = SessionId::from("ses_a");
    let batch = |from: Seq, to: Seq| -> Vec<SessionEvent> {
        (from..=to)
            .map(|seq| SessionEvent {
                session: s.clone(),
                seq,
                at: seq,
                turn: None,
                step: None,
                event: Event::User(User {
                    content: vec![Block::text("hi")],
                }),
            })
            .collect()
    };
    contract_wait(store.append(&s, &batch(1, 40))).unwrap();
    let refused = contract_wait(store.append(&s, &batch(42, 43)));
    assert_eq!(
        refused,
        Err(StoreError::Conflict {
            expected: 41,
            found: 42
        })
    );
    let kept = contract_wait(store.read(&s, 0, usize::MAX)).unwrap();
    assert_eq!(kept, batch(1, 40));
}

fn contract_wait<T>(f: future::BoxFuture<'_, T>) -> T {
    harness_core::contract::wait(f)
}

// RUN-28
#[test]
fn memory_store_passes_the_suite() {
    contract::run(MemoryStore::new);
    let t = contract::tally(MemoryStore::new);
    assert_eq!((t.ran, t.skipped.len()), (contract::CASES, 0));
    assert_eq!(contract::failures(MemoryStore::new), Vec::new());
    for name in contract::names() {
        contract::run_case(name, &MemoryStore::new());
    }
    assert_eq!(contract::names().len(), contract::CASES);
    // A refused first batch leaves no session behind.
    let store = MemoryStore::new();
    let s = SessionId::from("ses_a");
    let late = SessionEvent {
        session: s.clone(),
        seq: 2,
        at: 1,
        turn: None,
        step: None,
        event: Event::User(User {
            content: vec![Block::text("hi")],
        }),
    };
    assert!(contract_wait(store.append(&s, &[late])).is_err());
    assert_eq!(store.sessions(), Vec::new());
    assert_eq!(
        contract_wait(store.read(&s, 0, 10)),
        Err(StoreError::NotFound)
    );
}

/// A store that keeps every batch, numbering it on from its last seq
/// whatever seqs it holds: it never refuses a gap.
#[derive(Default)]
struct Lax {
    inner: MemoryStore,
    lock: Mutex<()>,
}

impl SessionStore for Lax {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> future::BoxFuture<'a, Result<(), StoreError>> {
        let _one = self.lock.lock().unwrap();
        let last = self.inner.events(session).last().map_or(0, |e| e.seq);
        let mut renumbered = events.to_vec();
        for (seq, e) in (last + 1..).zip(renumbered.iter_mut()) {
            e.seq = seq;
        }
        let stored = contract_wait(self.inner.append(session, &renumbered));
        future::ready(stored)
    }
    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> future::BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
        self.inner.read(session, after, limit)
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
}

// RUN-28
#[test]
fn store_suite_catches_a_store_that_accepts_gaps() {
    let failed = contract::failures(Lax::default);
    let names: Vec<&str> = failed.iter().map(|(name, _)| *name).collect();
    assert!(
        names.contains(&"gap_is_refused_and_nothing_is_written"),
        "{failed:?}"
    );
    let (_, why) = failed
        .iter()
        .find(|(name, _)| *name == "gap_is_refused_and_nothing_is_written")
        .unwrap();
    assert!(
        why.starts_with("gap_is_refused_and_nothing_is_written: "),
        "{why}"
    );
    // The cases a gap does not touch still pass on it.
    assert!(
        !names.contains(&"read_from_seq_returns_the_tail"),
        "{names:?}"
    );
}
