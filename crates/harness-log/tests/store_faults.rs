// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session store that follows a fault plan.

use harness_core::contract::wait;
use harness_core::*;
use harness_log::faults::{store_fault, FaultyStore};
use harness_log::*;

fn user(session: &SessionId, seq: Seq, text: &str) -> SessionEvent {
    SessionEvent {
        session: session.clone(),
        seq,
        at: 1_000 + seq,
        turn: None,
        step: None,
        event: Event::User(User {
            content: vec![Block::text(text)],
        }),
    }
}

fn status(session: &SessionId, seq: Seq) -> SessionEvent {
    SessionEvent {
        event: Event::SessionStatus(SessionStatus {
            mode: None,
            status: Status::Active,
            reason: None,
            calls: Vec::new(),
            deadline: None,
        }),
        ..user(session, seq, "")
    }
}

#[test]
fn fail_n_wrapper_counts() {
    let store = FaultyStore::new(MemoryStore::new());
    store.plan.fail_n("append", 2);
    let s = SessionId::from("ses_1");
    let batch = [user(&s, 1, "hi")];
    let got: Vec<_> = (0..3).map(|_| wait(store.append(&s, &batch))).collect();
    assert_eq!(got, [Err(store_fault()), Err(store_fault()), Ok(())]);
    assert_eq!(store.plan.hits("append"), 2);
    assert_eq!(store.plan.calls("append"), 3);
    assert_eq!(store_fault(), StoreError::Backend("fault plan".into()));
    // Only the third append reached the store.
    assert_eq!(store.inner.events(&s), batch);
}

#[test]
fn faults_narrowed_to_an_event_type_meet_only_batches_holding_it() {
    let mut store = FaultyStore::new(MemoryStore::new());
    store.only = Some("session.status");
    store.plan.always_fail("append");
    let s = SessionId::from("ses_1");
    assert_eq!(wait(store.append(&s, &[user(&s, 1, "hi")])), Ok(()));
    let mixed = [user(&s, 2, "again"), status(&s, 3)];
    assert_eq!(wait(store.append(&s, &mixed)), Err(store_fault()));
    assert_eq!(store.plan.calls("append"), 2);
    assert_eq!(store.plan.hits("append"), 1);
    store.plan.clear();
    assert_eq!(wait(store.append(&s, &mixed)), Ok(()));
    assert_eq!(store.plan.hits("append"), 1);
}

#[test]
fn an_unreadable_session_and_the_other_operations_follow_the_plan() {
    let store = FaultyStore::new(MemoryStore::new());
    let (a, b) = (SessionId::from("ses_a"), SessionId::from("ses_b"));
    wait(store.append(&a, &[user(&a, 1, "a")])).unwrap();
    wait(store.append(&b, &[user(&b, 1, "b")])).unwrap();
    *store.unreadable.lock().unwrap() = Some(a.clone());
    assert_eq!(wait(store.read(&a, 0, 10)), Err(store_fault()));
    assert_eq!(wait(store.read(&b, 0, 10)).unwrap().len(), 1);
    store.plan.fail_n("read", 1);
    assert_eq!(wait(store.read(&b, 0, 10)), Err(store_fault()));
    assert_eq!(wait(store.read(&b, 0, 10)).unwrap().len(), 1);
    store.plan.fail_n("purge", 1);
    assert_eq!(
        wait(store.purge(std::slice::from_ref(&b))),
        Err(store_fault())
    );
    assert_eq!(wait(store.purge(&[b])), Ok(1));
    store.plan.fail_n("list_meta", 1);
    assert_eq!(wait(store.list_meta(None, None, 10)), Err(store_fault()));
    assert_eq!(wait(store.list_meta(None, None, 10)), Ok(Vec::new()));
}

#[test]
fn a_planned_panic_names_the_operation() {
    let store = FaultyStore::new(MemoryStore::new());
    store.plan.panic_once("read");
    let s = SessionId::from("ses_1");
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = wait(store.read(&s, 0, 1));
    }));
    let text = caught.unwrap_err();
    assert_eq!(text.downcast_ref::<String>().unwrap(), "fault plan: read");
    assert_eq!(wait(store.read(&s, 0, 1)), Err(StoreError::NotFound));
}

#[test]
fn the_memory_store_passes_the_contract() {
    harness_log::store::contract::run(MemoryStore::new);
    let t = harness_log::store::contract::tally(MemoryStore::new);
    assert_eq!(t.ran, harness_log::store::contract::CASES);
    assert!(t.skipped.is_empty());
    // A faulty store with an empty plan is the store behind it.
    harness_log::store::contract::run(|| FaultyStore::new(MemoryStore::new()));
}

/// The text of a suite's panic.
fn failure(run: impl FnOnce()) -> String {
    let payload = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
        .expect_err("the canary passed the store contract");
    payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default()
}

/// A store whose reads give the first session's log, whichever is asked.
struct Mixed(MemoryStore);

impl SessionStore for Mixed {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> future::BoxFuture<'a, Result<(), StoreError>> {
        self.0.append(session, events)
    }
    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> future::BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
        let Some(first) = self.0.sessions().into_iter().next() else {
            return self.0.read(session, after, limit);
        };
        let log: Vec<SessionEvent> = self.0.events(&first);
        let page = log.into_iter().filter(|e| e.seq > after).take(limit);
        future::ready(Ok(page.collect()))
    }
    fn put_meta<'a>(&'a self, m: &'a SessionMeta) -> future::BoxFuture<'a, Result<(), StoreError>> {
        self.0.put_meta(m)
    }
    fn get_meta<'a>(
        &'a self,
        s: &'a SessionId,
    ) -> future::BoxFuture<'a, Result<Option<SessionMeta>, StoreError>> {
        self.0.get_meta(s)
    }
    fn list_meta<'a>(
        &'a self,
        owner: Option<&'a AppId>,
        after: Option<&'a SessionId>,
        limit: usize,
    ) -> future::BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
        self.0.list_meta(owner, after, limit)
    }
    fn purge<'a>(&'a self, s: &'a [SessionId]) -> future::BoxFuture<'a, Result<u64, StoreError>> {
        self.0.purge(s)
    }
}

#[test]
fn a_store_that_mixes_sessions_fails_the_contract() {
    let text = failure(|| harness_log::store::contract::run(|| Mixed(MemoryStore::new())));
    assert!(
        text.starts_with("sessions_do_not_see_each_other: "),
        "{text}"
    );
}

/// A store that keeps whatever it is given, gaps and all.
#[derive(Default)]
struct Lax {
    logs: std::sync::Mutex<std::collections::BTreeMap<SessionId, Vec<SessionEvent>>>,
    rows: MemoryStore,
}

impl Lax {
    fn logs(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::BTreeMap<SessionId, Vec<SessionEvent>>> {
        self.logs.lock().unwrap()
    }
}

impl SessionStore for Lax {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> future::BoxFuture<'a, Result<(), StoreError>> {
        self.logs()
            .entry(session.clone())
            .or_default()
            .extend_from_slice(events);
        future::ready(Ok(()))
    }
    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> future::BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
        let log = self.logs().get(session).cloned().unwrap_or_default();
        let page = log.into_iter().filter(|e| e.seq > after).take(limit);
        future::ready(Ok(page.collect()))
    }
    fn put_meta<'a>(&'a self, m: &'a SessionMeta) -> future::BoxFuture<'a, Result<(), StoreError>> {
        self.rows.put_meta(m)
    }
    fn get_meta<'a>(
        &'a self,
        s: &'a SessionId,
    ) -> future::BoxFuture<'a, Result<Option<SessionMeta>, StoreError>> {
        self.rows.get_meta(s)
    }
    fn list_meta<'a>(
        &'a self,
        owner: Option<&'a AppId>,
        after: Option<&'a SessionId>,
        limit: usize,
    ) -> future::BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
        self.rows.list_meta(owner, after, limit)
    }
    fn purge<'a>(&'a self, s: &'a [SessionId]) -> future::BoxFuture<'a, Result<u64, StoreError>> {
        let mut gone = 0;
        for id in s {
            gone += self.logs().remove(id).map_or(0, |l| l.len() as u64);
        }
        let _ = wait(self.rows.purge(s));
        future::ready(Ok(gone))
    }
}

#[test]
fn a_store_that_accepts_a_gap_fails_the_contract() {
    let text = failure(|| harness_log::store::contract::run(Lax::default));
    assert!(
        text.starts_with("append_refuses_a_gap_in_sequence_numbers: "),
        "{text}"
    );
}
