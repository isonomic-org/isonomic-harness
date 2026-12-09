// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! An app that goes and comes back, as a chat app does when it switches
//! streams, writes a status only into a session that has a call open for
//! it. Its other sessions get no event and keep their place in the list.

use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_host::*;
use harness_log::MemoryStore;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;

/// A client channel the test connects and disconnects.
struct Channel {
    connected: AtomicBool,
}

impl ClientToolChannel for Channel {
    fn invoke(
        &self,
        _: &AppId,
        _: &SessionId,
        _: &ToolCall,
    ) -> BoxFuture<'static, Result<(), ChannelError>> {
        ready(Ok(()))
    }

    fn is_connected(&self, _: &AppId) -> bool {
        self.connected.load(SeqCst)
    }
}

fn statuses(store: &MemoryStore, s: &SessionId) -> Vec<Status> {
    store
        .events(s)
        .iter()
        .filter_map(|e| match &e.event {
            Event::SessionStatus(st) => Some(st.status.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn only_a_session_awaiting_the_app_is_told_it_came_back() {
    let store = Arc::new(MemoryStore::new());
    let channel = Arc::new(Channel {
        connected: AtomicBool::new(true),
    });
    let clock = Arc::new(ManualClock::new(1_794_646_800_000));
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
        grants: None,
        files: None,
        skills: None,
        web: Default::default(),
        exec: None,
    };
    let host = Host::new(deps, memory_config());
    let app = Caller::app("chat", AppKind::FirstParty);
    let create = || {
        let made = host.create_session(&app, &PresetId::from("test"), CreateOptions::default());
        spawner.block_on(made).unwrap()
    };
    let (idle, waiting) = (create(), create());
    // One session's turn is done; the other's waits on a client call.
    model.text("Hello.");
    let hi = Input {
        content: vec![Block::text("Hi")],
        client_ref: None,
    };
    spawner.block_on(host.send(&app, &idle, hi)).unwrap();
    spawner.run();
    let tool = ToolSpec {
        name: "insert_block".into(),
        description: "Insert a block.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: vec![],
        concurrency: Concurrency::Serial,
        scope: None,
    };
    let tools = host.register_client_tools(&app, &waiting, vec![tool]);
    spawner.block_on(tools).unwrap();
    model.calls(&[("insert_block", "{}")]);
    let add = Input {
        content: vec![Block::text("Add a heading.")],
        client_ref: None,
    };
    spawner.block_on(host.send(&app, &waiting, add)).unwrap();
    spawner.run();
    let (idle_before, waiting_before) = (statuses(&store, &idle), statuses(&store, &waiting));
    let idle_len = store.events(&idle).len();

    // The app switches streams: gone, then back, twice.
    for _ in 0..2 {
        channel.connected.store(false, SeqCst);
        spawner.block_on(host.client_disconnected(&AppId::from("chat")));
        spawner.run();
        channel.connected.store(true, SeqCst);
        spawner.block_on(host.client_connected(&AppId::from("chat")));
        spawner.run();
    }

    assert_eq!(
        statuses(&store, &idle),
        idle_before,
        "no status for the idle one"
    );
    assert_eq!(store.events(&idle).len(), idle_len, "no event at all");
    let added = statuses(&store, &waiting)[waiting_before.len()..].to_vec();
    assert_eq!(
        added,
        [
            Status::AwaitingClient,
            Status::Active,
            Status::AwaitingClient,
            Status::Active
        ]
    );
}
