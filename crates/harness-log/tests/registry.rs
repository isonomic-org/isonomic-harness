// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Registry rows: one row by id, and the rows page by page.

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_log::*;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match f.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => v,
        std::task::Poll::Pending => panic!("the memory store never waits"),
    }
}

fn row(n: usize, app: &str) -> SessionMeta {
    SessionMeta {
        id: SessionId::new(format!("ses_{n:05}")),
        app: AppId::from(app),
        class: SessionClass::Interactive,
        preset: PresetRef {
            id: PresetId::from("chat"),
            version: 1,
        },
        title: None,
        status: Status::Active,
        archived: false,
        forked_from: None,
        created_at: n as Millis,
        updated_at: n as Millis,
        model: None,
        parent: None,
    }
}

fn store(rows: usize) -> MemoryStore {
    let store = MemoryStore::new();
    for n in 0..rows {
        let app = if n % 3 == 0 { "docs" } else { "chat" };
        block_on(store.put_meta(&row(n, app))).unwrap();
    }
    store
}

fn ids(rows: &[SessionMeta]) -> Vec<&str> {
    rows.iter().map(|m| m.id.as_str()).collect()
}

#[test]
fn one_row_is_read_by_its_id() {
    let store = store(4);
    let got = block_on(store.get_meta(&SessionId::new("ses_00002"))).unwrap();
    assert_eq!(got, Some(row(2, "chat")));
    let none = block_on(store.get_meta(&SessionId::new("ses_00009"))).unwrap();
    assert_eq!(none, None);
    block_on(store.purge(&[SessionId::new("ses_00002")])).unwrap();
    let gone = block_on(store.get_meta(&SessionId::new("ses_00002"))).unwrap();
    assert_eq!(gone, None);
}

#[test]
fn rows_come_in_pages_in_order_of_id() {
    let store = store(7);
    let first = block_on(store.list_meta(None, None, 3)).unwrap();
    assert_eq!(ids(&first), ["ses_00000", "ses_00001", "ses_00002"]);
    let second = block_on(store.list_meta(None, Some(&first[2].id), 3)).unwrap();
    assert_eq!(ids(&second), ["ses_00003", "ses_00004", "ses_00005"]);
    let third = block_on(store.list_meta(None, Some(&second[2].id), 3)).unwrap();
    assert_eq!(ids(&third), ["ses_00006"]);
    let end = block_on(store.list_meta(None, Some(&third[0].id), 3)).unwrap();
    assert!(end.is_empty());
    // A cursor that names no row still continues after where it would be.
    let between = SessionId::new("ses_000045");
    let rest = block_on(store.list_meta(None, Some(&between), 9)).unwrap();
    assert_eq!(ids(&rest), ["ses_00005", "ses_00006"]);
    assert!(block_on(store.list_meta(None, None, 0)).unwrap().is_empty());
}

#[test]
fn a_page_holds_only_the_owner_asked_for() {
    let store = store(7);
    let docs = AppId::from("docs");
    let first = block_on(store.list_meta(Some(&docs), None, 2)).unwrap();
    assert_eq!(ids(&first), ["ses_00000", "ses_00003"]);
    let rest = block_on(store.list_meta(Some(&docs), Some(&first[1].id), 2)).unwrap();
    assert_eq!(ids(&rest), ["ses_00006"]);
}

/// Counts the pages asked for and never answers more than a page.
struct Counting(MemoryStore, AtomicUsize);

impl SessionStore for Counting {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        self.0.append(session, events)
    }
    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
        self.0.read(session, after, limit)
    }
    fn put_meta<'a>(&'a self, meta: &'a SessionMeta) -> BoxFuture<'a, Result<(), StoreError>> {
        self.0.put_meta(meta)
    }
    fn get_meta<'a>(
        &'a self,
        session: &'a SessionId,
    ) -> BoxFuture<'a, Result<Option<SessionMeta>, StoreError>> {
        self.0.get_meta(session)
    }
    fn list_meta<'a>(
        &'a self,
        owner: Option<&'a AppId>,
        after: Option<&'a SessionId>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
        self.1.fetch_add(1, SeqCst);
        assert!(limit <= META_PAGE);
        self.0.list_meta(owner, after, limit)
    }
    fn purge<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<u64, StoreError>> {
        self.0.purge(sessions)
    }
}

#[test]
fn every_row_is_read_a_page_at_a_time() {
    let total = META_PAGE * 2 + 5;
    let store = Counting(store(total), AtomicUsize::new(0));
    let all = block_on(all_meta(&store, None)).unwrap();
    assert_eq!(all.len(), total);
    assert!(all.windows(2).all(|w| w[0].id < w[1].id));
    // Two full pages, the short one, and the empty one that ends it.
    assert_eq!(store.1.load(SeqCst), 4);
    let chat = AppId::from("chat");
    let own = block_on(all_meta(&store, Some(&chat))).unwrap();
    assert_eq!(own.len(), total - total.div_ceil(3));
    assert!(own.iter().all(|m| m.app == chat));
    let empty = MemoryStore::new();
    assert!(block_on(all_meta(&empty, None)).unwrap().is_empty());
}

/// Answers the same page whatever it is asked.
struct Stuck(MemoryStore);

impl SessionStore for Stuck {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        self.0.append(session, events)
    }
    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
        self.0.read(session, after, limit)
    }
    fn put_meta<'a>(&'a self, meta: &'a SessionMeta) -> BoxFuture<'a, Result<(), StoreError>> {
        self.0.put_meta(meta)
    }
    fn get_meta<'a>(
        &'a self,
        session: &'a SessionId,
    ) -> BoxFuture<'a, Result<Option<SessionMeta>, StoreError>> {
        self.0.get_meta(session)
    }
    fn list_meta<'a>(
        &'a self,
        owner: Option<&'a AppId>,
        _: Option<&'a SessionId>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
        self.0.list_meta(owner, None, limit)
    }
    fn purge<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<u64, StoreError>> {
        self.0.purge(sessions)
    }
}

#[test]
fn a_store_that_repeats_a_page_is_an_error_not_a_loop() {
    let got = block_on(all_meta(&Stuck(store(3)), None));
    assert!(matches!(got, Err(StoreError::Backend(_))), "{got:?}");
}
