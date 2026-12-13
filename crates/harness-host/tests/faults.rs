// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The host's own failures: an append the store refuses, a panic inside a
//! flush, a fault while a model stream is in flight, and a session that
//! cannot be loaded at engine start.

use harness_core::future::{BoxFuture, BoxStream, Stream};
use harness_core::*;
use harness_host::*;
use harness_log::{MemoryStore, ModelEvent, ModelRequest, SessionMeta, SessionStore, StoreError};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

/// The scripted model, with streams that can be held open: a held stream
/// gives its first words and then waits, as a slow model does.
#[derive(Default)]
struct Slow {
    scripted: Arc<ScriptedModel>,
    hold: AtomicBool,
    /// The cancel token of every stream started, in order.
    streams: Mutex<Vec<CancelToken>>,
}

struct Held(Option<ModelEvent>);

impl Stream for Held {
    type Item = Result<ModelEvent, ErrorInfo>;

    fn poll_next(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match self.0.take() {
            Some(first) => Poll::Ready(Some(Ok(first))),
            None => Poll::Pending,
        }
    }
}

impl ModelClient for Slow {
    fn caps(&self, model: &str) -> ModelCaps {
        self.scripted.caps(model)
    }

    fn stream(
        &self,
        req: ModelRequest,
        cancel: CancelToken,
    ) -> BoxStream<'static, Result<ModelEvent, ErrorInfo>> {
        self.streams.lock().unwrap().push(cancel.clone());
        if self.hold.load(SeqCst) {
            return Box::pin(Held(Some(ModelEvent::Text("Hel".into()))));
        }
        self.scripted.stream(req, cancel)
    }
}

/// What the store does with an append holding an event of one type.
#[derive(Clone, Copy, PartialEq)]
enum Trouble {
    Refuse,
    Panic,
}

/// A memory store that can fail appends and reads on request.
#[derive(Default)]
struct Flaky {
    inner: MemoryStore,
    /// The event type (`*` for any), how many more appends fail, and how.
    appends: Mutex<Option<(&'static str, usize, Trouble)>>,
    unreadable: Mutex<Option<SessionId>>,
    append_calls: Mutex<usize>,
}

impl Flaky {
    fn fail_appends(&self, event: &'static str, times: usize, how: Trouble) {
        *self.appends.lock().unwrap() = Some((event, times, how));
    }
}

impl SessionStore for Flaky {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        *self.append_calls.lock().unwrap() += 1;
        let hit = {
            let mut plan = self.appends.lock().unwrap();
            match plan.as_mut() {
                Some((name, left, how))
                    if *left > 0
                        && (*name == "*"
                            || events.iter().any(|e| e.event.type_name() == *name)) =>
                {
                    *left -= 1;
                    Some(*how)
                }
                _ => None,
            }
        };
        match hit {
            Some(Trouble::Panic) => panic!("the store fell over"),
            Some(Trouble::Refuse) => {
                Box::pin(async { Err(StoreError::Backend("disk full at /private/path".into())) })
            }
            None => self.inner.append(session, events),
        }
    }

    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
        if self.unreadable.lock().unwrap().as_ref() == Some(session) {
            return Box::pin(async { Err(StoreError::Backend("bad page".into())) });
        }
        self.inner.read(session, after, limit)
    }

    fn put_meta<'a>(&'a self, meta: &'a SessionMeta) -> BoxFuture<'a, Result<(), StoreError>> {
        self.inner.put_meta(meta)
    }

    fn get_meta<'a>(
        &'a self,
        session: &'a SessionId,
    ) -> BoxFuture<'a, Result<Option<SessionMeta>, StoreError>> {
        self.inner.get_meta(session)
    }

    fn list_meta<'a>(
        &'a self,
        owner: Option<&'a AppId>,
        after: Option<&'a SessionId>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
        self.inner.list_meta(owner, after, limit)
    }

    fn purge<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<u64, StoreError>> {
        self.inner.purge(sessions)
    }
}

struct Rig {
    host: Host,
    store: Arc<Flaky>,
    model: Arc<ScriptedModel>,
    slow: Arc<Slow>,
    spawner: Arc<MemorySpawner>,
    app: Caller,
}

impl Rig {
    fn new() -> Self {
        Self::over(Arc::new(Flaky::default()))
    }

    fn over(store: Arc<Flaky>) -> Self {
        let clock = Arc::new(ManualClock::new(1_794_646_800_000));
        let spawner = Arc::new(MemorySpawner::new(clock.clone()));
        let slow = Arc::new(Slow::default());
        let model = slow.scripted.clone();
        let deps = Deps {
            store: store.clone(),
            model: slow.clone(),
            clients: Arc::new(MemoryClients::default()),
            scopes: Arc::new(MemoryScopes::default()),
            blobs: Arc::new(MemoryBlobs::default()),
            spawner: spawner.clone(),
            clock,
            executor: Arc::new(InProcessExecutor::new(spawner.clone())),
            locale: Arc::new(FixedLocale),
            grants: None,
            kits: Vec::new(),
            files: None,
            skills: None,
            web: Default::default(),
            presets: Arc::new(MemoryPresets::default()),
            exec: None,
        };
        let mut cfg = memory_config();
        cfg.watchdog_ms = 1_000_000;
        Rig {
            host: Host::new(deps, cfg),
            store,
            model,
            slow,
            spawner,
            app: Caller::app("chat", AppKind::FirstParty),
        }
    }

    fn block_on<T>(&self, fut: impl std::future::Future<Output = T>) -> T {
        let out = self.spawner.block_on(fut);
        self.spawner.run();
        out
    }

    fn create(&self) -> SessionId {
        self.block_on(self.host.create_session(
            &self.app,
            &PresetId::from("test"),
            CreateOptions::default(),
        ))
        .unwrap()
    }

    fn send(&self, s: &SessionId, t: &str) -> Result<(), HostError> {
        let input = Input {
            content: vec![Block::text(t)],
            client_ref: None,
            user_action: None,
        };
        self.block_on(self.host.send(&self.app, s, input))
            .map(|_| ())
    }

    fn log(&self, s: &SessionId) -> Vec<SessionEvent> {
        self.store.inner.events(s)
    }

    fn types(&self, s: &SessionId) -> Vec<String> {
        self.log(s)
            .iter()
            .map(|e| e.event.type_name().to_owned())
            .collect()
    }

    fn audit(&self, kind: &str) -> Vec<AuditRecord> {
        self.block_on(self.host.activity(&Caller::shell(), None))
            .unwrap()
            .into_iter()
            .filter(|r| r.kind == kind)
            .collect()
    }

    fn turn_end(&self, s: &SessionId) -> Option<TurnEnd> {
        self.log(s).iter().rev().find_map(|e| match &e.event {
            Event::TurnEnd(t) => Some(t.clone()),
            _ => None,
        })
    }
}

fn count(types: &[String], name: &str) -> usize {
    types.iter().filter(|t| t.as_str() == name).count()
}

/// The log is whole: no gaps, every turn and step closed, and the failed
/// status last.
fn sealed_and_failed(r: &Rig, s: &SessionId, code: &str) {
    let log = r.log(s);
    for (i, e) in log.iter().enumerate() {
        assert_eq!(e.seq, i as u64 + 1, "seq gap");
    }
    let t = r.types(s);
    assert_eq!(count(&t, "turn.start"), count(&t, "turn.end"));
    assert_eq!(count(&t, "step.start"), count(&t, "step.end"));
    assert_eq!(t.last().map(String::as_str), Some("session.status"));
    let end = r.turn_end(s).unwrap();
    assert_eq!(end.stop, TurnStop::Failed);
    assert_eq!(end.error.unwrap().code, code);
    assert_eq!(r.send(s, "Again"), Err(HostError::SessionFailed));
}

#[test]
fn an_append_that_fails_once_is_tried_again() {
    let r = Rig::new();
    let s = r.create();
    r.store.fail_appends("assistant", 2, Trouble::Refuse);
    r.model.text("Hello there.");
    r.model.text("Greeting");
    r.send(&s, "Hi").unwrap();
    let t = r.types(&s);
    assert_eq!(
        count(&t, "assistant"),
        2,
        "the reply and the title, once each"
    );
    assert_eq!(r.turn_end(&s).unwrap().stop, TurnStop::Done);
    assert!(r.audit("session.fault").is_empty());
    r.model.text("Still here.");
    r.send(&s, "And now?").unwrap();
}

#[test]
fn an_append_the_store_keeps_refusing_seals_the_turn_and_fails_the_session() {
    let r = Rig::new();
    let s = r.create();
    let mut sub = r.block_on(r.host.subscribe(&r.app, &s, 0)).unwrap();
    r.store.fail_appends("assistant", 3, Trouble::Refuse);
    r.model.text("Hello there.");
    r.send(&s, "Hi").unwrap();
    sealed_and_failed(&r, &s, "store.append");
    let t = r.types(&s);
    assert_eq!(count(&t, "assistant"), 0, "what was not saved is given up");
    // Subscribers get exactly the log, the failed status included.
    let mut seen = Vec::new();
    for _ in 0..t.len() {
        seen.push(r.block_on(sub.next()).unwrap());
    }
    assert_eq!(seen, r.log(&s));
    assert!(matches!(
        &seen.last().unwrap().event,
        Event::SessionStatus(st) if st.status == Status::Failed
    ));
    // The person reads a plain sentence; the storage's words stay in the audit.
    let reason = r.turn_end(&s).unwrap().reason.unwrap();
    assert!(!reason.contains("/private/path"), "{reason}");
    let faults = r.audit("session.fault");
    assert_eq!(faults.len(), 1);
    assert!(faults[0].detail.starts_with("store.append"));
    let snap = r
        .block_on(r.host.open_session(&Caller::shell(), &s))
        .unwrap();
    assert_eq!(snap.summary.status, Status::Failed);
    assert_eq!(snap.turn_open, None);
}

#[test]
fn a_store_that_stays_down_stops_the_session_without_spinning() {
    let r = Rig::new();
    let s = r.create();
    let before = r.log(&s);
    r.store.fail_appends("*", usize::MAX, Trouble::Refuse);
    r.model.text("Never asked for.");
    let _ = r.send(&s, "Hi");
    assert_eq!(r.log(&s), before, "nothing reached the log");
    assert_eq!(r.send(&s, "Again"), Err(HostError::SessionFailed));
    // One rebuild from the log, then the host gives up: the first append
    // three times, the sealing append three times, and no more.
    let calls = *r.store.append_calls.lock().unwrap();
    r.host.tick();
    r.spawner.run();
    assert_eq!(*r.store.append_calls.lock().unwrap(), calls);
    assert_eq!(r.audit("session.fault").len(), 2);
    // Another session of the same app is untouched.
    *r.store.appends.lock().unwrap() = None;
    let other = r.create();
    r.model.text("Fine.");
    r.send(&other, "Hello?").unwrap();
    assert_eq!(r.turn_end(&other).unwrap().stop, TurnStop::Done);
}

#[test]
fn a_panic_inside_a_flush_fails_the_session_and_frees_the_next_flush() {
    let r = Rig::new();
    let s = r.create();
    r.store.fail_appends("assistant", 1, Trouble::Panic);
    r.model.text("Hello there.");
    let _ = r.send(&s, "Hi");
    // The seal reached the log through a later flush: the first one gave
    // the session back when it panicked.
    sealed_and_failed(&r, &s, "host.panic");
    assert_eq!(r.audit("session.fault").len(), 1);
    let other = r.create();
    r.model.text("Fine.");
    r.send(&other, "Hello?").unwrap();
    assert_eq!(r.turn_end(&other).unwrap().stop, TurnStop::Done);
}

#[test]
fn a_fault_cancels_the_model_stream_in_flight_and_starts_no_other() {
    let r = Rig::new();
    let s = r.create();
    // The reply is streaming: its first words came, the rest has not.
    r.slow.hold.store(true, SeqCst);
    r.send(&s, "Hi").unwrap();
    let cancelled = |r: &Rig| -> Vec<bool> {
        let streams = r.slow.streams.lock().unwrap();
        streams.iter().map(CancelToken::is_cancelled).collect()
    };
    assert_eq!(cancelled(&r), [false]);
    // The store stops taking appends, and the next thing to save is a
    // rename: the session fails while the stream is still open.
    r.store.fail_appends("title", 3, Trouble::Refuse);
    let renamed = r.host.rename_session(&r.app, &s, "Notes".into());
    r.block_on(renamed).unwrap();
    assert_eq!(
        cancelled(&r),
        [true],
        "the stream is cancelled, no other starts"
    );
    sealed_and_failed(&r, &s, "store.append");
    let t = r.types(&s);
    assert_eq!(count(&t, "assistant"), 0);
    assert_eq!(count(&t, "title"), 0);
    // The failed session asks the model for nothing more, whatever the
    // watchdog or a late caller does.
    r.host.tick();
    r.spawner.run();
    let _ = r.send(&s, "Still there?");
    assert_eq!(cancelled(&r), [true]);
    assert_eq!(r.audit("session.fault").len(), 1);
}

#[test]
fn recovery_goes_on_past_a_session_it_cannot_load() {
    let r = Rig::new();
    let (bad, good) = (r.create(), r.create());
    r.model.text("One.");
    r.send(&bad, "Hi").unwrap();
    r.model.text("Two.");
    r.send(&good, "Hi").unwrap();
    // A second host over the same store, as after a restart.
    let store = r.store.clone();
    *store.unreadable.lock().unwrap() = Some(bad.clone());
    let r2 = Rig::over(store);
    assert_eq!(r2.block_on(r2.host.recover()), Ok(1));
    let failed = r2.audit("session.recover_failed");
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].session, bad);
    r2.model.text("Back.");
    r2.send(&good, "Still there?").unwrap();
    assert_eq!(r2.turn_end(&good).unwrap().stop, TurnStop::Done);
    // Once it can be read, the session loads on demand.
    *r2.store.unreadable.lock().unwrap() = None;
    r2.model.text("Me too.");
    r2.send(&bad, "And you?").unwrap();
}
