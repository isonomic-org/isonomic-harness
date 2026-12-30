// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A client tool's result that comes as soon as its call is in the log.
//!
//! The store here answers each client call from inside the append that
//! takes its `tool.call` event: the earliest an app reading the log can
//! answer, before the host has dispatched the call, whether the call is
//! dispatched in the same flush or after the calls before it. Each result
//! must be taken once, the turn must end, and no call is sent to the app.

#![allow(deprecated)]
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_log::{MemoryStore, SessionMeta, SessionStore, StoreError};
use std::sync::{Arc, Mutex, OnceLock};

/// A memory store that answers every `insert_block` call it takes.
#[derive(Default)]
struct Answering {
    inner: MemoryStore,
    host: OnceLock<Host>,
    answered: Mutex<Vec<CallId>>,
}

impl SessionStore for Answering {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            self.inner.append(session, events).await?;
            let calls: Vec<CallId> = events
                .iter()
                .filter_map(|e| match &e.event {
                    Event::ToolCall(c) if c.tool == "insert_block" => Some(c.call.clone()),
                    _ => None,
                })
                .collect();
            let Some(host) = self.host.get() else {
                return Ok(());
            };
            for call in calls {
                self.answered.lock().unwrap().push(call.clone());
                let app = Caller::app("chat", AppKind::FirstParty);
                let done = ClientOutcome::Ok(vec![Block::text("Inserted.")]);
                let took = host
                    .client_tool_result(&app, session, &call, done, None)
                    .await;
                took.expect("the result is taken");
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

/// Run one turn whose model calls `insert_block` `n` times, each answered
/// as its call is logged, and check every result was taken once.
fn answered_as_logged(n: usize) {
    let store = Arc::new(Answering::default());
    let clock = Arc::new(ManualClock::new(1_794_646_800_000));
    let spawner = Arc::new(MemorySpawner::new(clock.clone()));
    let model = Arc::new(ScriptedModel::default());
    let clients = Arc::new(MemoryClients::default());
    let deps = Deps {
        store: store.clone(),
        model: model.clone(),
        clients: clients.clone(),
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
    let run = |fut: BoxFuture<'_, Result<(), HostError>>| {
        spawner.block_on(fut).unwrap();
        spawner.run();
    };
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
    run(host.register_client_tools(&app, &s, vec![tool]));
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

    assert_eq!(
        store.answered.lock().unwrap().len(),
        n,
        "every call answered"
    );
    let log = store.inner.events(&s);
    let results: Vec<_> = log
        .iter()
        .filter_map(|e| match &e.event {
            Event::ToolResult(r) => Some(r.outcome.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        results,
        vec![ToolOutcome::Ok; n],
        "taken once, none dropped"
    );
    let ended = log
        .iter()
        .any(|e| matches!(&e.event, Event::TurnEnd(t) if t.stop == TurnStop::Done));
    assert!(ended, "the turn ends");
    // Answered already, so the call is not sent to the app as well.
    assert!(clients.invoked.lock().unwrap().is_empty());
    let audit = spawner
        .block_on(host.activity(&Caller::shell(), None))
        .unwrap();
    assert!(!audit.iter().any(|r| r.kind == "tool.result.late"));
    let snap = spawner.block_on(host.open_session(&app, &s)).unwrap();
    assert_eq!(snap.summary.status, Status::Active);
    assert!(snap.awaiting_client.is_empty());
}

#[test]
fn a_result_that_comes_as_its_call_is_logged_is_taken_once() {
    answered_as_logged(1);
}

#[test]
fn a_later_serial_call_answered_before_it_is_dispatched_is_taken() {
    answered_as_logged(2);
    answered_as_logged(5);
}
