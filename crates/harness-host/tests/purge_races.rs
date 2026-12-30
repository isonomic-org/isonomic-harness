// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A purge that meets other work, and a purge a store fails.
//!
//! The store here can run a purge at a chosen point of another call, the
//! way a purge on another thread would land there: as a row is written,
//! as an append is on its way, or between a load's read and its end. It
//! takes an append whatever its sequence, as a store does whose append
//! was already on its way when the purge deleted the log.

#![allow(deprecated)]
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_log::{SessionMeta, SessionStore, StoreError};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};

/// Where the purge lands.
#[derive(Clone, Copy, PartialEq)]
enum At {
    /// Before a row is written.
    Row,
    /// Before an append is taken.
    Append,
    /// After a load has read the whole log.
    Read,
    /// As the rows are listed.
    List,
}

#[derive(Default)]
struct Racy {
    logs: Mutex<BTreeMap<SessionId, Vec<SessionEvent>>>,
    rows: Mutex<BTreeMap<SessionId, SessionMeta>>,
    /// The host to purge "chat" on, and where; taken when it fires.
    race: Mutex<Option<(Host, At)>>,
    fail_purge: AtomicBool,
    /// The store's purge fails from the end of the purge that races.
    fail_after_race: AtomicBool,
    /// The store's purge waits while this is set.
    hold_purge: AtomicBool,
}

impl Racy {
    /// Purge "chat" now, if a purge is armed for this point.
    async fn fire(&self, at: At) {
        let armed = {
            let mut race = self.race.lock().unwrap();
            match race.as_ref() {
                Some((_, point)) if *point == at => race.take(),
                _ => None,
            }
        };
        if let Some((host, _)) = armed {
            let purged = host.purge(&Caller::shell(), &AppId::from("chat")).await;
            purged.expect("the purge that raced the call");
            let fails = self.fail_after_race.load(SeqCst);
            self.fail_purge.fetch_or(fails, SeqCst);
        }
    }

    fn log(&self, s: &SessionId) -> Vec<SessionEvent> {
        let logs = self.logs.lock().unwrap();
        logs.get(s).cloned().unwrap_or_default()
    }

    fn row(&self, s: &SessionId) -> Option<SessionMeta> {
        self.rows.lock().unwrap().get(s).cloned()
    }
}

impl SessionStore for Racy {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            self.fire(At::Append).await;
            let mut logs = self.logs.lock().unwrap();
            let log = logs.entry(session.clone()).or_default();
            log.extend_from_slice(events);
            Ok(())
        })
    }

    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
        Box::pin(async move {
            let log = self.log(session);
            let rest = log.into_iter().filter(|e| e.seq > after);
            let page: Vec<SessionEvent> = rest.take(limit).collect();
            if page.is_empty() {
                self.fire(At::Read).await;
            }
            Ok(page)
        })
    }

    fn put_meta<'a>(&'a self, meta: &'a SessionMeta) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            self.fire(At::Row).await;
            let mut rows = self.rows.lock().unwrap();
            rows.insert(meta.id.clone(), meta.clone());
            Ok(())
        })
    }

    fn get_meta<'a>(
        &'a self,
        session: &'a SessionId,
    ) -> BoxFuture<'a, Result<Option<SessionMeta>, StoreError>> {
        Box::pin(async move {
            self.fire(At::List).await;
            Ok(self.row(session))
        })
    }

    fn list_meta<'a>(
        &'a self,
        owner: Option<&'a AppId>,
        after: Option<&'a SessionId>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
        Box::pin(async move {
            self.fire(At::List).await;
            let rows = self.rows.lock().unwrap();
            let of = rows
                .values()
                .filter(|m| after.is_none_or(|a| &m.id > a))
                .filter(|m| owner.is_none_or(|o| &m.app == o));
            Ok(of.take(limit).cloned().collect())
        })
    }

    fn purge<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<u64, StoreError>> {
        Box::pin(async move {
            let held = |_: &mut Context<'_>| match self.hold_purge.load(SeqCst) {
                true => Poll::Pending,
                false => Poll::Ready(()),
            };
            std::future::poll_fn(held).await;
            if self.fail_purge.load(SeqCst) {
                return Err(StoreError::Backend("the disk is gone".into()));
            }
            let (mut logs, mut rows) = (self.logs.lock().unwrap(), self.rows.lock().unwrap());
            let mut gone = 0;
            for s in sessions {
                gone += logs.remove(s).map_or(0, |l| l.len() as u64);
                rows.remove(s);
            }
            Ok(gone)
        })
    }
}

/// Memory blobs whose delete can fail.
#[derive(Default)]
struct Blobs {
    inner: MemoryBlobs,
    fail_delete: AtomicBool,
}

impl BlobStore for Blobs {
    fn put(
        &self,
        owner: &AppId,
        s: &SessionId,
        media_type: &str,
        bytes: Vec<u8>,
    ) -> BoxFuture<'static, Result<BlobId, StoreError>> {
        self.inner.put(owner, s, media_type, bytes)
    }

    fn get(&self, id: &BlobId) -> BoxFuture<'static, Result<Blob, StoreError>> {
        self.inner.get(id)
    }

    fn delete_for(&self, sessions: &[SessionId]) -> BoxFuture<'static, Result<u64, StoreError>> {
        if self.fail_delete.load(SeqCst) {
            return Box::pin(async { Err(StoreError::Backend("the blobs are locked".into())) });
        }
        self.inner.delete_for(sessions)
    }
}

struct Rig {
    host: Host,
    store: Arc<Racy>,
    blobs: Arc<Blobs>,
    model: Arc<ScriptedModel>,
    spawner: Arc<MemorySpawner>,
    app: Caller,
}

/// A host over `store`, as the engine builds one when it starts.
fn start(store: Arc<Racy>, cfg: HostConfig) -> Rig {
    let clock = Arc::new(ManualClock::new(1_794_646_800_000));
    let spawner = Arc::new(MemorySpawner::new(clock.clone()));
    let model = Arc::new(ScriptedModel::default());
    let blobs = Arc::new(Blobs::default());
    let deps = Deps {
        store: store.clone(),
        model: model.clone(),
        clients: Arc::new(MemoryClients::default()),
        scopes: Arc::new(MemoryScopes::default()),
        blobs: blobs.clone(),
        spawner: spawner.clone(),
        clock,
        executor: Arc::new(InProcessExecutor::new(spawner.clone())),
        locale: Arc::new(FixedLocale),
        grants: None,
        kits: Vec::new(),
        results: std::sync::Arc::new(harness_tools::MemoryResults::new()),
        files: None,
        skills: None,
        web: Default::default(),
        presets: Arc::new(MemoryPresets::default()),
        exec: None,
        notifier: None,
        desktop: None,
    };
    Rig {
        host: Host::new(deps, cfg),
        store,
        blobs,
        model,
        spawner,
        app: Caller::app("chat", AppKind::FirstParty),
    }
}

impl Rig {
    fn new() -> Self {
        start(Arc::new(Racy::default()), memory_config())
    }

    fn block_on<T>(&self, fut: impl std::future::Future<Output = T>) -> T {
        let out = self.spawner.block_on(fut);
        self.spawner.run();
        out
    }

    fn create(&self) -> SessionId {
        let made =
            self.host
                .create_session(&self.app, &PresetId::from("test"), CreateOptions::default());
        self.block_on(made).unwrap()
    }

    fn send(&self, s: &SessionId, text: &str) {
        let input = Input {
            content: vec![Block::text(text)],
            client_ref: None,
            user_action: None,
            screen: false,
        };
        self.block_on(self.host.send(&self.app, s, input)).unwrap();
    }

    /// A purge of "chat" lands at `at` of the next call that gets there.
    fn race(&self, at: At) {
        *self.store.race.lock().unwrap() = Some((self.host.clone(), at));
    }

    fn raced(&self) -> bool {
        self.store.race.lock().unwrap().is_none()
    }

    fn purge(&self) -> Result<PurgeReport, HostError> {
        let purged = self.host.purge(&Caller::shell(), &AppId::from("chat"));
        self.block_on(purged)
    }

    fn open(&self, s: &SessionId) -> Result<(), HostError> {
        let opened = self.host.open_session(&self.app, s);
        self.block_on(opened).map(|_| ())
    }

    fn audit(&self) -> Vec<AuditRecord> {
        let records = self.host.activity(&Caller::shell(), None);
        self.block_on(records).unwrap()
    }

    fn last_stop(&self, s: &SessionId) -> Option<TurnStop> {
        let log = self.store.log(s);
        log.into_iter().rev().find_map(|e| match e.event {
            Event::TurnEnd(t) => Some(t.stop),
            _ => None,
        })
    }

    /// Nothing of the session is left in the store.
    fn gone(&self, s: &SessionId) -> bool {
        self.store.log(s).is_empty() && self.store.row(s).is_none()
    }
}

#[test]
fn a_load_that_races_a_purge_writes_no_row_back() {
    let first = Rig::new();
    let s = first.create();
    // The row disagrees with the log about the model, so a load writes
    // it again. A host started over the same store has yet to load it.
    let row = first.store.row(&s).unwrap();
    let edited = SessionMeta {
        model: Some("another".into()),
        ..row
    };
    first.block_on(first.store.put_meta(&edited)).unwrap();
    let rig = start(first.store.clone(), memory_config());
    rig.race(At::Row);
    assert_eq!(rig.open(&s), Err(HostError::NotFound));
    assert!(rig.raced());
    assert!(rig.gone(&s), "the purged session's row was written back");
    assert_eq!(rig.open(&s), Err(HostError::NotFound));
}

#[test]
fn a_load_that_read_the_log_before_a_purge_ended_is_not_kept() {
    let first = Rig::new();
    let s = first.create();
    let rig = start(first.store.clone(), memory_config());
    // The whole purge runs between the load's read and its end.
    rig.race(At::Read);
    assert_eq!(rig.open(&s), Err(HostError::NotFound));
    assert!(rig.raced());
    assert!(rig.gone(&s));
    // The session is not held: nothing more is saved for it.
    let renamed = rig.host.rename_session(&rig.app, &s, "Late".into());
    assert_eq!(rig.block_on(renamed), Err(HostError::NotFound));
    assert!(rig.gone(&s));
    // A session created after the purge loads as any other, on a host
    // that has yet to hold it.
    let next = rig.create();
    let other = start(rig.store.clone(), memory_config());
    assert_eq!(other.open(&next), Ok(()));
}

#[test]
fn a_row_written_as_a_purge_ends_goes_again() {
    let rig = Rig::new();
    let s = rig.create();
    // The flush has appended and published the title; the purge lands
    // as it writes the row.
    rig.race(At::Row);
    let renamed = rig.host.rename_session(&rig.app, &s, "Late".into());
    rig.block_on(renamed).unwrap();
    assert!(rig.raced());
    assert!(rig.gone(&s), "the purged session's row was written back");
    assert_eq!(rig.open(&s), Err(HostError::NotFound));
}

#[test]
fn an_archive_that_races_a_purge_answers_not_found_and_leaves_no_row() {
    let rig = Rig::new();
    let s = rig.create();
    rig.race(At::Row);
    let archived = rig.host.archive_session(&rig.app, &s, true);
    assert_eq!(rig.block_on(archived), Err(HostError::NotFound));
    assert!(rig.raced());
    assert!(rig.gone(&s));
}

#[test]
fn events_that_land_after_the_purge_go_again_and_reach_nobody() {
    let rig = Rig::new();
    let s = rig.create();
    let before = rig.store.log(&s).len() as u64;
    let mut sub = rig
        .block_on(rig.host.subscribe(&rig.app, &s, before))
        .unwrap();
    // The purge deletes the log while the title's append is on its way;
    // the store then takes the append.
    rig.race(At::Append);
    let renamed = rig.host.rename_session(&rig.app, &s, "Late".into());
    rig.block_on(renamed).unwrap();
    assert!(rig.raced());
    assert!(rig.gone(&s), "what landed after the purge was left");
    assert_eq!(rig.block_on(sub.next()), None, "nobody is told of it");
    assert!(rig.audit().is_empty());
    assert_eq!(rig.open(&s), Err(HostError::NotFound));
}

#[test]
fn a_purge_the_store_fails_holds_nothing_and_a_later_one_finishes() {
    // A turn with a tool call is two steps of 110 tokens: the app may
    // spend two such turns, and not a third step after them.
    let mut cfg = memory_config();
    cfg.app_limits.tokens = Some(500);
    let rig = start(Arc::new(Racy::default()), cfg);
    let s = rig.create();
    rig.model.calls(&[("now", "{}")]);
    rig.send(&s, "What time is it?");
    let log = rig.store.log(&s);
    let mut sub = rig.block_on(rig.host.subscribe(&rig.app, &s, 0)).unwrap();
    let records = rig.audit();
    assert!(!records.is_empty());

    rig.store.fail_purge.store(true, SeqCst);
    assert!(matches!(rig.purge(), Err(HostError::Store(_))));
    // The session the purge stopped is not left held: its subscribers
    // end once they have read the log, and what the store kept loads
    // again, with its record.
    for _ in 0..log.len() {
        assert!(rig.block_on(sub.next()).is_some());
    }
    assert_eq!(rig.block_on(sub.next()), None);
    assert_eq!(rig.store.log(&s), log);
    assert_eq!(rig.audit(), records);
    assert_eq!(rig.open(&s), Ok(()));
    // The app's usage is counted once, not once more for the reload.
    rig.model.calls(&[("now", "{}")]);
    rig.send(&s, "And now?");
    assert_eq!(rig.last_stop(&s), Some(TurnStop::Done));
    // The app is let in again, and the next purge finishes the work.
    let other = rig.create();
    rig.store.fail_purge.store(false, SeqCst);
    let report = rig.purge().unwrap();
    assert_eq!(report.sessions, 2);
    assert!(rig.gone(&s) && rig.gone(&other));
    assert!(rig.audit().is_empty());
    assert_eq!(rig.open(&s), Err(HostError::NotFound));
}

#[test]
fn a_purge_the_blobs_fail_keeps_the_rows_for_the_next_one() {
    let rig = Rig::new();
    let s = rig.create();
    let put = rig
        .blobs
        .put(&AppId::from("chat"), &s, "text/plain", b"notes".to_vec());
    let blob = rig.block_on(put).unwrap();
    rig.blobs.fail_delete.store(true, SeqCst);
    assert!(matches!(rig.purge(), Err(HostError::Store(_))));
    // While a blob of the session is left, so is its row: the next
    // purge finds the session by it.
    assert!(rig.store.row(&s).is_some());
    assert!(!rig.store.log(&s).is_empty());
    assert!(rig.block_on(rig.blobs.get(&blob)).is_ok());
    rig.blobs.fail_delete.store(false, SeqCst);
    let report = rig.purge().unwrap();
    assert_eq!((report.sessions, report.blobs), (1, 1));
    assert!(rig.gone(&s));
    assert_eq!(
        rig.block_on(rig.blobs.get(&blob)),
        Err(StoreError::NotFound)
    );
}

#[test]
fn a_late_append_the_store_cannot_delete_is_no_fault_and_goes_with_the_next_purge() {
    let rig = Rig::new();
    let s = rig.create();
    // The purge deletes the log while the title's append is on its way;
    // the store takes the append, and then fails to delete it again.
    rig.store.fail_after_race.store(true, SeqCst);
    rig.race(At::Append);
    let renamed = rig.host.rename_session(&rig.app, &s, "Late".into());
    rig.block_on(renamed).unwrap();
    assert!(rig.raced());
    // The purged session is not treated as one that failed: its app's
    // audit stays cleared, and no loop is rebuilt from the deleted log.
    assert_eq!(rig.audit(), Vec::new());
    let left = rig.store.log(&s);
    assert_eq!(left.len(), 1, "only the late append is left: {left:?}");
    assert!(rig.store.row(&s).is_none());
    assert_eq!(rig.open(&s), Err(HostError::NotFound));
    // The log that is left has no row; the next purge is told of it.
    rig.store.fail_purge.store(false, SeqCst);
    let report = rig.purge().unwrap();
    assert_eq!((report.sessions, report.events), (1, 1));
    assert!(rig.gone(&s));
    assert!(rig.audit().is_empty());
}

#[test]
fn a_fork_made_as_a_purge_ends_is_not_kept() {
    let first = Rig::new();
    let s = first.create();
    first.model.text("Hello.");
    first.send(&s, "Hi");
    let turn = first.store.log(&s).into_iter().find_map(|e| e.turn);
    // A host that has yet to mint an id lists the rows as it forks: the
    // whole purge runs there, after the fork read its parent.
    let rig = start(first.store.clone(), memory_config());
    assert_eq!(rig.open(&s), Ok(()));
    rig.race(At::List);
    let at = ForkPoint::AfterTurn(turn.unwrap());
    let forked = rig.host.fork_session(&rig.app, &s, at, ForkReason::Branch);
    assert_eq!(rig.block_on(forked), Err(HostError::NotFound));
    assert!(rig.raced());
    assert!(rig.gone(&s));
    let rows = rig
        .block_on(harness_log::all_meta(&*rig.store, None))
        .unwrap();
    assert_eq!(rows, Vec::new(), "the fork of a purged session was kept");
}

struct Woken(AtomicBool);

impl Wake for Woken {
    fn wake(self: Arc<Self>) {
        self.0.store(true, SeqCst);
    }
}

#[test]
fn a_second_purge_waits_for_the_first_and_answers_for_itself() {
    let rig = Rig::new();
    let s = rig.create();
    let purge = || rig.host.purge(&Caller::shell(), &AppId::from("chat"));
    let mut idle = Context::from_waker(Waker::noop());
    let failed = |polled| matches!(polled, Poll::Ready(Err(HostError::Store(_))));
    // The first purge is in the store, which will fail it, when the
    // second one comes: the second has no answer yet.
    rig.store.hold_purge.store(true, SeqCst);
    rig.store.fail_purge.store(true, SeqCst);
    let mut first = purge();
    assert!(first.as_mut().poll(&mut idle).is_pending());
    let woken = Arc::new(Woken(AtomicBool::new(false)));
    let waker = Waker::from(woken.clone());
    let mut cx = Context::from_waker(&waker);
    let mut second = purge();
    let early = second.as_mut().poll(&mut cx);
    assert!(early.is_pending(), "answered before the first: {early:?}");
    // The first fails, and the second is told to go on. It purges what
    // the first left, and the store fails it too: that is its answer.
    rig.store.hold_purge.store(false, SeqCst);
    assert!(failed(first.as_mut().poll(&mut idle)));
    assert!(woken.0.load(SeqCst), "the waiting purge was not woken");
    assert!(failed(second.as_mut().poll(&mut cx)));
    assert!(!rig.gone(&s));

    // When the store works again by the second one's turn, the second
    // does the work the first could not, and reports it as its own.
    rig.store.hold_purge.store(true, SeqCst);
    let (mut first, mut second) = (purge(), purge());
    assert!(first.as_mut().poll(&mut idle).is_pending());
    assert!(second.as_mut().poll(&mut idle).is_pending());
    rig.store.hold_purge.store(false, SeqCst);
    assert!(failed(first.as_mut().poll(&mut idle)));
    rig.store.fail_purge.store(false, SeqCst);
    let Poll::Ready(Ok(report)) = second.as_mut().poll(&mut idle) else {
        panic!("the second purge did not finish");
    };
    assert_eq!(report.sessions, 1);
    assert!(rig.gone(&s));
    assert_eq!(rig.purge().map(|r| r.sessions), Ok(0));
}
