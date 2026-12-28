// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session's row is written before its events reach a subscriber, so a
//! list read as soon as an event arrives already shows what it changed:
//! a title, above all.
//!
//! The store here reads a subscription each time a row is written, and
//! keeps one trace of what the subscriber had seen and what each row held.

#![allow(deprecated)]
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_log::{MemoryStore, SessionMeta, SessionStore, StoreError};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

#[derive(Default)]
struct Watching {
    inner: MemoryStore,
    sub: Mutex<Option<Subscription>>,
    trace: Mutex<Vec<&'static str>>,
}

impl Watching {
    /// What the subscriber can read now, without waiting.
    fn read_ready(&self) {
        let mut sub = self.sub.lock().unwrap();
        let Some(sub) = sub.as_mut() else {
            return;
        };
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            let mut next = sub.next();
            match next.as_mut().poll(&mut cx) {
                Poll::Ready(Some(e)) => {
                    if matches!(e.event, Event::Title(_)) {
                        self.trace.lock().unwrap().push("title event seen");
                    }
                }
                _ => return,
            }
        }
    }
}

impl SessionStore for Watching {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        self.inner.append(session, events)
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
        Box::pin(async move {
            self.read_ready();
            self.inner.put_meta(meta).await?;
            if meta.title.is_some() {
                self.trace.lock().unwrap().push("titled row written");
            }
            Ok(())
        })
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

#[test]
fn the_row_carries_the_title_before_the_title_event_arrives() {
    let store = Arc::new(Watching::default());
    let clock = Arc::new(ManualClock::new(1_794_646_800_000));
    let spawner = Arc::new(MemorySpawner::new(clock.clone()));
    let model = Arc::new(ScriptedModel::default());
    let deps = Deps {
        store: store.clone(),
        model: model.clone(),
        clients: Arc::new(MemoryClients::default()),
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
    let app = Caller::app("chat", AppKind::FirstParty);
    let made = host.create_session(&app, &PresetId::from("test"), CreateOptions::default());
    let s = spawner.block_on(made).unwrap();
    // Subscribed before the turn: its first rows are written before the
    // title's batch, so by then the subscriber reads the live feed.
    let sub = spawner.block_on(host.subscribe(&app, &s, 0)).unwrap();
    *store.sub.lock().unwrap() = Some(sub);
    model.text("Hello there.");
    model.text("Greeting");
    let input = Input {
        content: vec![Block::text("Hi")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    spawner.block_on(host.send(&app, &s, input)).unwrap();
    spawner.run();
    store.read_ready();

    let trace = store.trace.lock().unwrap().clone();
    assert_eq!(trace.first(), Some(&"titled row written"), "{trace:?}");
    assert!(trace.contains(&"title event seen"), "{trace:?}");
    let listed = spawner
        .block_on(host.list_sessions(&app, SessionFilter::default()))
        .unwrap();
    assert_eq!(listed.items[0].title.as_deref(), Some("Greeting"));
}
