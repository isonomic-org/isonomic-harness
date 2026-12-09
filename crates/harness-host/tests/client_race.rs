// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A client tool's result that comes as soon as its call is in the log.
//!
//! The store here answers a client call from inside the append that takes
//! its `tool.call` event: the earliest an app reading the log can answer,
//! before the host has dispatched the call. The result must be taken, the
//! turn must end, and the call is not sent to the app again.

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_log::{MemoryStore, SessionMeta, SessionStore, StoreError};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, OnceLock};

/// A memory store that answers the first `insert_block` call it takes.
#[derive(Default)]
struct Answering {
    inner: MemoryStore,
    host: OnceLock<Host>,
    answered: AtomicBool,
}

impl SessionStore for Answering {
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
            if let (Some(call), Some(host)) = (call, self.host.get()) {
                if !self.answered.swap(true, SeqCst) {
                    let app = Caller::app("chat", AppKind::FirstParty);
                    let done = ClientOutcome::Ok(vec![Block::text("Inserted.")]);
                    let took = host.client_tool_result(&app, session, &call, done).await;
                    took.expect("the result is taken");
                }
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

    fn list_meta<'a>(
        &'a self,
        owner: Option<&'a AppId>,
    ) -> BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
        self.inner.list_meta(owner)
    }

    fn purge<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<u64, StoreError>> {
        self.inner.purge(sessions)
    }
}

#[test]
fn a_result_that_comes_as_its_call_is_logged_is_taken_once() {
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
        grants: None,
        files: None,
        skills: None,
        web: Default::default(),
        exec: None,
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
    model.calls(&[("insert_block", "{}")]);
    model.text("Added.");
    let input = Input {
        content: vec![Block::text("Add a heading.")],
        client_ref: None,
    };
    spawner.block_on(host.send(&app, &s, input)).unwrap();
    spawner.run();

    assert!(store.answered.load(SeqCst), "the store answered the call");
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
        [ToolOutcome::Ok],
        "taken once, not dropped as late"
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
