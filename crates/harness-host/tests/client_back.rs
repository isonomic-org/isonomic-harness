// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! An app that goes and comes back, as a chat app does when it switches
//! streams, writes a status only into a session that has a call open for
//! it. Its other sessions get no event and keep their place in the list.
//! A session shown awaiting the app is active again as soon as no call is
//! open for it: answered, timed out, cancelled, or loaded after a restart.

#![allow(deprecated)]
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
        kits: Vec::new(),
        results: std::sync::Arc::new(harness_tools::MemoryResults::new()),
        web: Default::default(),
        exec: None,
        notifier: None,
        presets: Arc::new(harness_host::MemoryPresets::default()),
        desktop: None,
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
        user_action: None,
        screen: false,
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
        user_action: None,
        screen: false,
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

/// A host over `store`, as the engine builds one when it starts.
struct Rig {
    host: Host,
    model: Arc<ScriptedModel>,
    spawner: Arc<MemorySpawner>,
    clock: Arc<ManualClock>,
    channel: Arc<Channel>,
}

fn start(store: Arc<MemoryStore>, connected: bool) -> Rig {
    let channel = Arc::new(Channel {
        connected: AtomicBool::new(connected),
    });
    let clock = Arc::new(ManualClock::new(1_794_646_800_000));
    let spawner = Arc::new(MemorySpawner::new(clock.clone()));
    let model = Arc::new(ScriptedModel::default());
    let deps = Deps {
        store,
        model: model.clone(),
        clients: channel.clone(),
        scopes: Arc::new(MemoryScopes::default()),
        blobs: Arc::new(MemoryBlobs::default()),
        spawner: spawner.clone(),
        clock: clock.clone(),
        executor: Arc::new(InProcessExecutor::new(spawner.clone())),
        locale: Arc::new(FixedLocale),
        grants: None,
        files: None,
        skills: None,
        kits: Vec::new(),
        results: std::sync::Arc::new(harness_tools::MemoryResults::new()),
        web: Default::default(),
        exec: None,
        notifier: None,
        presets: Arc::new(harness_host::MemoryPresets::default()),
        desktop: None,
    };
    Rig {
        host: Host::new(deps, memory_config()),
        model,
        spawner,
        clock,
        channel,
    }
}

/// A session whose turn waits on a client call while the app is gone.
fn awaiting(r: &Rig) -> SessionId {
    let app = Caller::app("chat", AppKind::FirstParty);
    let made = r
        .host
        .create_session(&app, &PresetId::from("test"), CreateOptions::default());
    let s = r.spawner.block_on(made).unwrap();
    let tool = ToolSpec {
        name: "insert_block".into(),
        description: "Insert a block.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: vec![],
        concurrency: Concurrency::Serial,
        scope: None,
    };
    let tools = r.host.register_client_tools(&app, &s, vec![tool]);
    r.spawner.block_on(tools).unwrap();
    r.model.calls(&[("insert_block", "{}")]);
    r.model.text("The app did not answer.");
    let add = Input {
        content: vec![Block::text("Add a heading.")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    r.spawner.block_on(r.host.send(&app, &s, add)).unwrap();
    r.spawner.run();
    r.channel.connected.store(false, SeqCst);
    r.spawner
        .block_on(r.host.client_disconnected(&AppId::from("chat")));
    r.spawner.run();
    s
}

#[test]
fn a_session_whose_calls_timed_out_is_active_again_at_once() {
    let store = Arc::new(MemoryStore::new());
    let r = start(store.clone(), true);
    let s = awaiting(&r);
    assert_eq!(statuses(&store, &s).last(), Some(&Status::AwaitingClient));
    r.clock.advance(6_000);
    r.spawner.wake_timers();
    r.spawner.run();
    let after = statuses(&store, &s);
    assert_eq!(after.last(), Some(&Status::Active), "{after:?}");
    // The app coming back has nothing more to say.
    let len = store.events(&s).len();
    r.channel.connected.store(true, SeqCst);
    r.spawner
        .block_on(r.host.client_connected(&AppId::from("chat")));
    r.spawner.run();
    assert_eq!(statuses(&store, &s), after);
    let tail: Vec<Event> = store.events(&s)[len..]
        .iter()
        .map(|e| e.event.clone())
        .collect();
    assert!(
        !tail.iter().any(|e| matches!(e, Event::SessionStatus(_))),
        "{tail:?}"
    );
}

#[test]
fn a_session_loaded_after_a_restart_shows_no_stale_wait() {
    let store = Arc::new(MemoryStore::new());
    let s = awaiting(&start(store.clone(), true));
    assert_eq!(statuses(&store, &s).last(), Some(&Status::AwaitingClient));
    // The engine restarts; the app is connected again.
    let r = start(store.clone(), true);
    r.spawner.block_on(r.host.recover()).unwrap();
    r.spawner.run();
    let after = statuses(&store, &s);
    assert_eq!(after.last(), Some(&Status::Active), "{after:?}");
}

/// The open call of an awaiting session.
fn open_call(store: &MemoryStore, s: &SessionId) -> CallId {
    let calls = store.events(s).into_iter().find_map(|e| match e.event {
        Event::ToolCall(c) => Some(c.call),
        _ => None,
    });
    calls.expect("a client call")
}

#[test]
fn a_session_answered_or_cancelled_while_the_app_is_gone_is_active_again() {
    let app = Caller::app("chat", AppKind::FirstParty);
    // Answered from the log while the app is reported gone.
    let store = Arc::new(MemoryStore::new());
    let r = start(store.clone(), true);
    let s = awaiting(&r);
    let call = open_call(&store, &s);
    let done = ClientOutcome::Ok(vec![Block::text("Inserted.")]);
    r.spawner
        .block_on(r.host.client_tool_result(&app, &s, &call, done, None))
        .unwrap();
    r.spawner.run();
    let after = statuses(&store, &s);
    assert_eq!(after.last(), Some(&Status::Active), "{after:?}");
    // Cancelled while the app is gone.
    let store = Arc::new(MemoryStore::new());
    let r = start(store.clone(), true);
    let s = awaiting(&r);
    r.spawner.block_on(r.host.cancel(&app, &s)).unwrap();
    r.spawner.run();
    let after = statuses(&store, &s);
    assert_eq!(after.last(), Some(&Status::Active), "{after:?}");
}

#[test]
fn a_session_loaded_while_the_app_is_away_shows_no_stale_wait() {
    let store = Arc::new(MemoryStore::new());
    let s = awaiting(&start(store.clone(), true));
    let r = start(store.clone(), false);
    r.spawner.block_on(r.host.recover()).unwrap();
    r.spawner.run();
    let after = statuses(&store, &s);
    assert_eq!(after.last(), Some(&Status::Active), "{after:?}");
}

/// Two client calls open while the app is gone; one is answered. The
/// status names only the other, once, before that call's result.
#[test]
fn a_session_with_a_call_still_open_names_only_that_one() {
    let app = Caller::app("chat", AppKind::FirstParty);
    let store = Arc::new(MemoryStore::new());
    let r = start(store.clone(), true);
    let made = r
        .host
        .create_session(&app, &PresetId::from("test"), CreateOptions::default());
    let s = r.spawner.block_on(made).unwrap();
    let tool = ToolSpec {
        name: "insert_block".into(),
        description: "Insert a block.".into(),
        input_schema: Value::object([("type", Value::from("object"))]),
        kind: ToolKind::Client,
        effects: vec![],
        concurrency: Concurrency::Parallel,
        scope: None,
    };
    let tools = r.host.register_client_tools(&app, &s, vec![tool]);
    r.spawner.block_on(tools).unwrap();
    r.model
        .calls(&[("insert_block", "{}"), ("insert_block", "{}")]);
    r.model.text("Done.");
    let add = Input {
        content: vec![Block::text("Add two headings.")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    r.spawner.block_on(r.host.send(&app, &s, add)).unwrap();
    r.spawner.run();
    r.channel.connected.store(false, SeqCst);
    r.spawner
        .block_on(r.host.client_disconnected(&AppId::from("chat")));
    r.spawner.run();
    let calls: Vec<CallId> = store
        .events(&s)
        .into_iter()
        .filter_map(|e| match e.event {
            Event::ToolCall(c) => Some(c.call),
            _ => None,
        })
        .collect();
    assert_eq!(calls.len(), 2);
    let from = store.events(&s).len();
    let done = ClientOutcome::Ok(vec![Block::text("Inserted.")]);
    r.spawner
        .block_on(r.host.client_tool_result(&app, &s, &calls[0], done, None))
        .unwrap();
    r.spawner.run();
    let tail: Vec<Event> = store.events(&s)[from..]
        .iter()
        .map(|e| e.event.clone())
        .collect();
    let named: Vec<&SessionStatus> = tail
        .iter()
        .filter_map(|e| match e {
            Event::SessionStatus(st) => Some(st),
            _ => None,
        })
        .collect();
    assert_eq!(named.len(), 1, "{tail:?}");
    assert_eq!(named[0].status, Status::AwaitingClient);
    assert_eq!(named[0].calls, [calls[1].clone()]);
    let at = |f: &dyn Fn(&Event) -> bool| tail.iter().position(f).unwrap();
    let status = at(&|e| matches!(e, Event::SessionStatus(_)));
    let result = at(&|e| matches!(e, Event::ToolResult(t) if t.call == calls[0]));
    assert!(status < result, "{tail:?}");
}
