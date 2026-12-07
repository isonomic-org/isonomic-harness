// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a session used is read back from its log when a restarted host
//! loads it: a restart hands no budget back, to the session or its app.

use harness_core::*;
use harness_host::*;
use harness_log::MemoryStore;
use harness_policy::Limits;
use std::sync::Arc;

struct Rig {
    host: Host,
    model: Arc<ScriptedModel>,
    spawner: Arc<MemorySpawner>,
    app: Caller,
}

/// A host over `store`, as the engine builds one when it starts.
fn start(store: Arc<MemoryStore>, cfg: HostConfig) -> Rig {
    let clock = Arc::new(ManualClock::new(1_794_646_800_000));
    let spawner = Arc::new(MemorySpawner::new(clock.clone()));
    let model = Arc::new(ScriptedModel::default());
    let deps = Deps {
        store,
        model: model.clone(),
        clients: Arc::new(MemoryClients::default()),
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
        presets: Arc::new(MemoryPresets::default()),
        exec: None,
    };
    Rig {
        host: Host::new(deps, cfg),
        model,
        spawner,
        app: Caller::app("chat", AppKind::FirstParty),
    }
}

impl Rig {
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
        };
        self.block_on(self.host.send(&self.app, s, input)).unwrap();
    }
}

fn last_end(store: &MemoryStore, s: &SessionId) -> TurnEnd {
    let end = store
        .events(s)
        .into_iter()
        .rev()
        .find_map(|e| match e.event {
            Event::TurnEnd(t) => Some(t),
            _ => None,
        });
    end.expect("a turn ended")
}

/// Each model step costs 110 tokens; the limit is 200 for a session or
/// for an app.
fn limited(session: bool) -> HostConfig {
    let limits = Limits {
        tokens: Some(200),
        ..Limits::default()
    };
    let mut cfg = memory_config();
    cfg.watchdog_ms = 1_000_000;
    match session {
        true => cfg.session_limits = limits,
        false => cfg.app_limits = limits,
    }
    cfg
}

#[test]
fn a_restart_hands_no_budget_back() {
    for session in [true, false] {
        let store = Arc::new(MemoryStore::new());
        let first = start(store.clone(), limited(session));
        let s = first.create();
        // A reply and a title: two steps, 220 tokens, over the limit
        // only as the turn ends.
        first.model.text("Hello.");
        first.send(&s, "Hi");
        assert_eq!(last_end(&store, &s).stop, TurnStop::Done);

        // The engine restarts. The next turn stops after its first step:
        // the log already holds more than the limit allows.
        let second = start(store.clone(), limited(session));
        assert_eq!(second.block_on(second.host.recover()), Ok(1));
        second.model.calls(&[("now", "{}")]);
        second.send(&s, "What time is it?");
        let end = last_end(&store, &s);
        assert_eq!(end.stop, TurnStop::Budget, "session limit: {session}");
        let hit = end.budget.expect("the budget that ran out");
        assert_eq!(
            (hit.kind, hit.limit, hit.used),
            (BudgetKind::Tokens, 200, 330)
        );
    }
}

#[test]
fn a_session_loaded_twice_is_counted_once_for_its_app() {
    let store = Arc::new(MemoryStore::new());
    let mut cfg = limited(false);
    cfg.app_limits.tokens = Some(400);
    let first = start(store.clone(), cfg.clone());
    let s = first.create();
    first.model.text("Hello.");
    first.send(&s, "Hi");
    // Recovery loads it, and opening it again does not load it anew: 220
    // tokens used, and one more two-step turn stays under 400 until its
    // second step ends.
    let second = start(store.clone(), cfg);
    assert_eq!(second.block_on(second.host.recover()), Ok(1));
    assert_eq!(second.block_on(second.host.recover()), Ok(1));
    second
        .block_on(second.host.open_session(&second.app, &s))
        .unwrap();
    second.model.calls(&[("now", "{}")]);
    second.send(&s, "What time is it?");
    assert_eq!(last_end(&store, &s).stop, TurnStop::Done);
}
