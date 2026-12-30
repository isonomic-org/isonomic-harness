// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A loaded session's meter is the sum of every `step.end` usage of its
//! log.

use harness_core::*;
use harness_host::*;
use harness_log::{SessionMeta, SessionStore};
use harness_policy::Limits;

/// `events` with every `session.start` naming the built-in `chat` at the
/// version the harness ships.
fn on_chat(mut events: Vec<SessionEvent>) -> Vec<SessionEvent> {
    let (_, parsed) = harness_preset::builtin("chat").expect("a built-in");
    let version = parsed.preset.expect("it parses").reference.version;
    for e in &mut events {
        if let Event::SessionStart(s) = &mut e.event {
            s.preset = PresetRef {
                id: PresetId::from("chat"),
                version,
            };
        }
    }
    events
}

fn row(events: &[SessionEvent]) -> SessionMeta {
    let start = events.iter().find_map(|e| match &e.event {
        Event::SessionStart(s) => Some(s.clone()),
        _ => None,
    });
    let start = start.expect("a session.start");
    SessionMeta {
        id: events[0].session.clone(),
        app: start.app,
        class: start.class,
        preset: start.preset,
        title: None,
        status: Status::Active,
        archived: false,
        forked_from: None,
        created_at: events[0].at,
        updated_at: events.last().map_or(0, |e| e.at),
        model: None,
        parent: None,
    }
}

#[test]
fn meters_rebuild_from_log() {
    let events = on_chat(harness_testkit::fixtures::tool_heavy().events);
    let id = events[0].session.clone();
    let used = events
        .iter()
        .fold(Usage::default(), |sum, e| match &e.event {
            Event::StepEnd(StepEnd { usage: Some(u), .. }) => sum.plus(*u),
            _ => sum,
        });
    let tokens = used.input_tokens + used.output_tokens;
    assert!(tokens > 0, "the fixture used tokens");
    // One token more than the log holds: the next step's usage passes it,
    // and the hit names the meter rebuilt from the log plus that step.
    let mut cfg = memory_config();
    cfg.watchdog_ms = 1_000_000;
    cfg.session_limits = Limits {
        tokens: Some(tokens + 1),
        ..Limits::default()
    };
    let m = MemoryHost::with(cfg);
    m.block_on(m.store.append(&id, &events)).unwrap();
    m.block_on(SessionStore::put_meta(&*m.store, &row(&events)))
        .unwrap();
    assert_eq!(m.block_on(m.host.recover()), Ok(1));
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    m.model.calls(&[("now", "{}")]);
    let input = Input {
        content: vec![Block::text("What time is it?")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(&a, &id, input)).unwrap();
    m.run();
    let end = m
        .store
        .events(&id)
        .into_iter()
        .rev()
        .find_map(|e| match e.event {
            Event::TurnEnd(t) => Some(t),
            _ => None,
        });
    let end = end.expect("the new turn ended");
    assert_eq!(end.stop, TurnStop::Budget);
    let hit = end.budget.expect("the session's budget");
    // A scripted step reports 100 input and 10 output tokens.
    assert_eq!((hit.kind, hit.used), (BudgetKind::Tokens, tokens + 110));
}
