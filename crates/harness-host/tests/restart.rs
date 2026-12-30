// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a session used is read back from its log when a restarted host
//! loads it: a restart hands no budget back, to the session or its app.

#![allow(deprecated)]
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
            user_action: None,
            screen: false,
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

/// A session made with a limit of 150 tokens a turn (a step costs 110).
fn capped(rig: &Rig) -> SessionId {
    let opts = CreateOptions {
        limits: Some(Limits {
            tokens: Some(150),
            ..Limits::default()
        }),
        ..CreateOptions::default()
    };
    let made = rig
        .host
        .create_session(&rig.app, &PresetId::from("test"), opts);
    rig.block_on(made).unwrap()
}

fn started(store: &MemoryStore, s: &SessionId) -> SessionStart {
    match store.events(s).remove(0).event {
        Event::SessionStart(start) => start,
        other => panic!("{other:?}"),
    }
}

/// A turn whose first two model steps call a tool, 220 tokens before
/// its third; how it ended.
fn two_steps(rig: &Rig, store: &MemoryStore, s: &SessionId) -> TurnEnd {
    rig.model.calls(&[("now", "{}")]);
    rig.model.calls(&[("now", "{}")]);
    rig.send(s, "What time is it?");
    last_end(store, s)
}

#[test]
fn the_limits_a_session_was_made_with_hold_after_a_restart() {
    let store = Arc::new(MemoryStore::new());
    let mut cfg = memory_config();
    cfg.watchdog_ms = 1_000_000;
    let first = start(store.clone(), cfg.clone());
    let s = capped(&first);
    let plain = first.create();
    let wanted = StartLimits {
        tokens: Some(150),
        ..StartLimits::default()
    };
    assert_eq!(started(&store, &s).limits, Some(wanted));
    let hit = |end: TurnEnd| {
        assert_eq!(end.stop, TurnStop::Budget);
        let b = end.budget.expect("the budget that ran out");
        (b.kind, b.limit)
    };
    assert_eq!(
        hit(two_steps(&first, &store, &s)),
        (BudgetKind::Tokens, 150)
    );

    // The engine restarts: the session's own limit is read from its log.
    let second = start(store.clone(), cfg.clone());
    assert_eq!(second.block_on(second.host.recover()), Ok(2));
    assert_eq!(
        hit(two_steps(&second, &store, &s)),
        (BudgetKind::Tokens, 150)
    );
    // A session made without limits runs on its preset's, as before.
    assert_eq!(two_steps(&second, &store, &plain).stop, TurnStop::Done);

    // A fork is made with its parent's limits and keeps them too.
    let turn = store
        .events(&s)
        .iter()
        .find_map(|e| e.turn.clone())
        .unwrap();
    let at = ForkPoint::AfterTurn(turn);
    let fork = second
        .host
        .fork_session(&second.app, &s, at, ForkReason::Branch);
    let fork = second.block_on(fork).unwrap();
    assert_eq!(started(&store, &fork).limits, Some(wanted));
    let third = start(store.clone(), cfg);
    assert_eq!(
        hit(two_steps(&third, &store, &fork)),
        (BudgetKind::Tokens, 150)
    );
}

#[test]
fn a_session_without_limits_of_its_own_records_none() {
    let store = Arc::new(MemoryStore::new());
    let rig = start(store.clone(), memory_config());
    let plain = rig.create();
    let empty = CreateOptions {
        limits: Some(Limits::default()),
        ..CreateOptions::default()
    };
    let made = rig
        .host
        .create_session(&rig.app, &PresetId::from("test"), empty);
    let empty = rig.block_on(made).unwrap();
    for s in [plain, empty] {
        assert_eq!(started(&store, &s).limits, None);
        let line = harness_log::encode(&store.events(&s)[..1]);
        assert!(!line.contains("limits"), "{line}");
    }
}
