// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! An app that drops its connection as soon as it reads a client call.
//!
//! The store here disconnects the app from inside the append that takes
//! the call's `tool.call` event: the earliest an app reading the log can
//! go, before the host has dispatched the call, whether the call is
//! dispatched in the same flush or after the calls before it. The log, and
//! so a subscriber that comes back and reads it, must show the session
//! awaiting the app with the call named, and the session must not stay
//! active with the call open and nobody told. The same holds for an app
//! that goes after the call reached it, and for one that comes back and
//! goes again.

#![allow(deprecated)]
use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_host::*;
use harness_log::{MemoryStore, SessionMeta, SessionStore, StoreError};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll, Waker};

/// When the app goes.
#[derive(Clone, Copy, Debug)]
enum When {
    /// As the first call is logged, the host told before or after the
    /// channel shows it.
    AsLogged { told_first: bool },
    /// After the call reached it.
    AfterInvoke,
}

/// A client channel the test connects and disconnects.
struct Channel {
    connected: AtomicBool,
    invoked: Mutex<Vec<CallId>>,
}

impl ClientToolChannel for Channel {
    fn invoke(
        &self,
        _: &AppId,
        _: &SessionId,
        call: &ToolCall,
    ) -> BoxFuture<'static, Result<(), ChannelError>> {
        if !self.connected.load(SeqCst) {
            return ready(Err(ChannelError("not connected".into())));
        }
        self.invoked.lock().unwrap().push(call.call.clone());
        ready(Ok(()))
    }

    fn is_connected(&self, _: &AppId) -> bool {
        self.connected.load(SeqCst)
    }
}

/// A memory store whose app goes as the first `insert_block` call is
/// logged, unless `gone` is set from the start (the app goes later).
struct Dropping {
    inner: MemoryStore,
    host: OnceLock<Host>,
    channel: Arc<Channel>,
    first: Mutex<Option<CallId>>,
    /// The host is told of the disconnect before the channel shows it.
    told_first: bool,
    gone: AtomicBool,
}

impl SessionStore for Dropping {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            self.inner.append(session, events).await?;
            let call = events.iter().find_map(|e| match &e.event {
                Event::ToolCall(c) if c.tool == "insert_block" => Some(c.call.clone()),
                _ => None,
            });
            let (Some(call), Some(host)) = (call, self.host.get()) else {
                return Ok(());
            };
            self.first.lock().unwrap().get_or_insert(call);
            if !self.gone.swap(true, SeqCst) {
                if !self.told_first {
                    self.channel.connected.store(false, SeqCst);
                }
                host.client_disconnected(&AppId::from("chat")).await;
                self.channel.connected.store(false, SeqCst);
            }
            Ok(())
        })
    }

    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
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

/// Whether a subscriber that starts after `from` reads, without waiting,
/// a status that names `call` as awaiting the app.
fn subscriber_sees(
    host: &Host,
    spawner: &MemorySpawner,
    s: &SessionId,
    from: Seq,
    call: &CallId,
) -> bool {
    let app = Caller::app("chat", AppKind::FirstParty);
    let mut sub = spawner.block_on(host.subscribe(&app, s, from)).unwrap();
    let mut cx = Context::from_waker(Waker::noop());
    let mut seen = false;
    loop {
        let mut next = sub.next();
        match next.as_mut().poll(&mut cx) {
            Poll::Ready(Some(e)) => {
                seen |= matches!(&e.event, Event::SessionStatus(st)
                    if st.status == Status::AwaitingClient && st.calls.contains(call));
            }
            _ => return seen,
        }
    }
}

/// One turn whose model calls `insert_block` `n` times, with the app
/// going `when`.
fn dropped(n: usize, when: When) {
    let told_first = matches!(when, When::AsLogged { told_first: true });
    let channel = Arc::new(Channel {
        connected: AtomicBool::new(true),
        invoked: Mutex::new(Vec::new()),
    });
    let store = Arc::new(Dropping {
        inner: MemoryStore::new(),
        host: OnceLock::new(),
        channel: channel.clone(),
        first: Mutex::new(None),
        told_first,
        gone: AtomicBool::new(matches!(when, When::AfterInvoke)),
    });
    let clock = Arc::new(ManualClock::new(1_794_646_800_000));
    let time = clock.clone();
    let spawner = Arc::new(MemorySpawner::new(clock.clone()));
    let model = Arc::new(ScriptedModel::default());
    let deps = Deps {
        store: store.clone(),
        model: model.clone(),
        clients: channel.clone(),
        scopes: Arc::new(MemoryScopes::default()),
        blobs: Arc::new(MemoryBlobs::default()),
        spawner: spawner.clone(),
        clock,
        executor: Arc::new(InProcessExecutor::new(spawner.clone())),
        locale: Arc::new(FixedLocale),
        presets: Arc::new(harness_host::MemoryPresets::default()),
        grants: None,
        kits: Vec::new(),
        results: std::sync::Arc::new(harness_tools::MemoryResults::new()),
        files: None,
        skills: None,
        web: Default::default(),
        exec: None,
        notifier: None,
        desktop: None,
    };
    let host = Host::new(deps, memory_config());
    let _ = store.host.set(host.clone());
    let app = Caller::app("chat", AppKind::FirstParty);
    let made = host.create_session(&app, &PresetId::from("test"), CreateOptions::default());
    let s = spawner.block_on(made).unwrap();
    let tool = ToolSpec {
        name: "insert_block".into(),
        description: "Insert a block.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: vec![],
        concurrency: Concurrency::Serial,
        scope: None,
    };
    spawner
        .block_on(host.register_client_tools(&app, &s, vec![tool]))
        .unwrap();
    model.calls(&vec![("insert_block", "{}"); n]);
    model.text("Added.");
    let input = Input {
        content: vec![Block::text("Add a heading.")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    spawner.block_on(host.send(&app, &s, input)).unwrap();
    spawner.run();
    if matches!(when, When::AfterInvoke) {
        assert_eq!(channel.invoked.lock().unwrap().len(), 1, "{when:?}");
        channel.connected.store(false, SeqCst);
        spawner.block_on(host.client_disconnected(&AppId::from("chat")));
        spawner.run();
    }

    let first = store
        .first
        .lock()
        .unwrap()
        .clone()
        .expect("a call was logged");
    let log = store.inner.events(&s);
    let awaiting = log.iter().any(|e| {
        matches!(&e.event, Event::SessionStatus(st)
            if st.status == Status::AwaitingClient && st.calls.contains(&first))
    });
    assert!(
        awaiting,
        "n = {n}, {when:?}: the log shows the call awaiting the app"
    );
    let snap = spawner.block_on(host.open_session(&app, &s)).unwrap();
    assert_eq!(
        snap.summary.status,
        Status::AwaitingClient,
        "n = {n}, {when:?}"
    );
    assert_eq!(
        snap.awaiting_client,
        std::slice::from_ref(&first),
        "n = {n}, {when:?}"
    );
    if !matches!(when, When::AfterInvoke) {
        assert!(
            channel.invoked.lock().unwrap().is_empty(),
            "n = {n}, {when:?}"
        );
    }
    // A subscriber that comes back reads it, from the start or from the
    // call itself.
    let at = log
        .iter()
        .find(|e| matches!(&e.event, Event::ToolCall(c) if c.call == first))
        .map(|e| e.seq)
        .unwrap();
    for from in [0, at] {
        let seen = subscriber_sees(&host, &spawner, &s, from, &first);
        assert!(seen, "n = {n}, {when:?}: a subscriber from {from} sees it");
    }

    // The first call times out; each later one is dispatched with the app
    // still gone, and is named as awaiting it in its turn.
    let calls: Vec<CallId> = log
        .iter()
        .filter_map(|e| match &e.event {
            Event::ToolCall(c) => Some(c.call.clone()),
            _ => None,
        })
        .collect();
    for later in calls.iter().skip(1) {
        time.advance(6_000);
        spawner.wake_timers();
        spawner.run();
        let log = store.inner.events(&s);
        let named = log.iter().any(|e| {
            matches!(&e.event, Event::SessionStatus(st)
                if st.status == Status::AwaitingClient && st.calls.contains(later))
        });
        assert!(named, "n = {n}, {when:?}: {later} awaits the app");
    }

    // The app comes back: the session is active again, and nothing is
    // shown awaiting it. Gone again, the open call is named again.
    channel.connected.store(true, SeqCst);
    spawner.block_on(host.client_connected(&AppId::from("chat")));
    spawner.run();
    let snap = spawner.block_on(host.open_session(&app, &s)).unwrap();
    assert_eq!(snap.summary.status, Status::Active, "n = {n}, {when:?}");
    assert!(snap.awaiting_client.is_empty(), "n = {n}, {when:?}");
    let open = calls.last().unwrap();
    channel.connected.store(false, SeqCst);
    spawner.block_on(host.client_disconnected(&AppId::from("chat")));
    spawner.run();
    let snap = spawner.block_on(host.open_session(&app, &s)).unwrap();
    assert_eq!(
        snap.summary.status,
        Status::AwaitingClient,
        "n = {n}, {when:?}"
    );
    assert_eq!(
        snap.awaiting_client,
        std::slice::from_ref(open),
        "n = {n}, {when:?}"
    );
}

#[test]
fn an_app_that_goes_as_its_call_is_logged_sees_the_session_await_it() {
    dropped(1, When::AsLogged { told_first: false });
    dropped(1, When::AsLogged { told_first: true });
}

#[test]
fn an_app_that_goes_before_a_later_serial_call_sees_the_session_await_it() {
    dropped(2, When::AsLogged { told_first: false });
    dropped(2, When::AsLogged { told_first: true });
}

#[test]
fn an_app_that_goes_after_the_call_reached_it_sees_the_session_await_it() {
    dropped(1, When::AfterInvoke);
}
