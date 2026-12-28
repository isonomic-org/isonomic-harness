// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A fork whose point is not in its parent's log is not loaded: recovery
//! records why and goes on, and the fork is refused with a readable error
//! instead of being given the whole parent. An intact fork still loads.

use harness_core::*;
use harness_host::*;
use harness_log::{SessionMeta, SessionStore, StoreError};

fn text(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

/// A session with one turn and a fork after it: (host, parent, fork).
fn forked() -> (MemoryHost, SessionId, SessionId) {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    m.model.text("Blue.");
    m.block_on(m.host.send(&a, &s, text("A color?"))).unwrap();
    m.run();
    let turn = m.log(&s).iter().find_map(|e| e.turn.clone()).unwrap();
    let at = ForkPoint::AfterTurn(turn);
    let child = m.block_on(m.host.fork_session(&a, &s, at, ForkReason::Branch));
    (m, s, child.unwrap())
}

/// A second host over `m`'s store, as after a restart; `damage` may
/// change each session's events and row on the way.
fn restart(
    m: &MemoryHost,
    damage: impl Fn(&mut Vec<SessionEvent>, &mut SessionMeta),
) -> (MemoryHost, Caller) {
    let mut cfg = memory_config();
    cfg.watchdog_ms = 1_000_000;
    let m2 = MemoryHost::with(cfg);
    let metas = m.block_on(harness_log::all_meta(&*m.store, None)).unwrap();
    for mut meta in metas {
        let mut events = m.store.events(&meta.id);
        damage(&mut events, &mut meta);
        m2.block_on(m2.store.append(&meta.id, &events)).unwrap();
        m2.block_on(m2.store.put_meta(&meta)).unwrap();
    }
    let a = m2.caller(&m2.app_token("chat", AppKind::FirstParty));
    (m2, a)
}

fn recover_failed(m: &MemoryHost) -> Vec<AuditRecord> {
    let all = m.block_on(m.host.activity(&Caller::shell(), None));
    let all = all.unwrap().into_iter();
    all.filter(|r| r.kind == "session.recover_failed").collect()
}

#[test]
fn a_fork_whose_point_is_missing_is_refused_not_given_the_whole_parent() {
    let (m, s, child) = forked();
    // The fork's point names a seq the parent's log does not hold.
    let (m2, a) = restart(&m, |events, meta| {
        for e in events.iter_mut() {
            if let Event::Forked(f) = &mut e.event {
                f.at_seq = 9_999;
            }
        }
        if let Some((_, at)) = &mut meta.forked_from {
            *at = 9_999;
        }
    });
    assert_eq!(m2.block_on(m2.host.recover()), Ok(1));
    let failed = recover_failed(&m2);
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].session, child);
    assert!(
        failed[0].detail.contains("fork point"),
        "{}",
        failed[0].detail
    );
    // Asked for by name, the fork is refused with the reason.
    let turn = m2.log(&s).iter().find_map(|e| e.turn.clone()).unwrap();
    let again = m2
        .host
        .fork_session(&a, &child, ForkPoint::AfterTurn(turn), ForkReason::Branch);
    match m2.block_on(again) {
        Err(HostError::Store(StoreError::Backend(why))) => {
            assert!(why.contains("fork point, seq 9999"), "{why}");
            assert!(why.contains(child.as_str()), "{why}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    let sent = m2.host.send(&a, &child, text("Still there?"));
    assert!(matches!(m2.block_on(sent), Err(HostError::Store(_))));
    // The parent is untouched and goes on.
    m2.model.text("Green.");
    m2.block_on(m2.host.send(&a, &s, text("Another?"))).unwrap();
}

#[test]
fn an_intact_fork_still_loads_with_its_parent_prefix() {
    let (m, _, child) = forked();
    let (m2, a) = restart(&m, |_, _| {});
    assert_eq!(m2.block_on(m2.host.recover()), Ok(2));
    assert!(recover_failed(&m2).is_empty());
    m2.model.text("Red.");
    m2.block_on(m2.host.send(&a, &child, text("And another?")))
        .unwrap();
    let req = m2.model.requests.lock().unwrap();
    let last = req
        .iter()
        .rev()
        .find(|r| r.system != harness_log::history::TITLE_PROMPT);
    let texts: Vec<String> = last
        .unwrap()
        .messages
        .iter()
        .flat_map(|m| m.content.iter())
        .filter_map(|p| match p {
            harness_log::Part::Text { text } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["A color?", "Blue.", "And another?"]);
}
