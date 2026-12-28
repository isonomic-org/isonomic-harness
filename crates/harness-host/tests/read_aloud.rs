// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read aloud: the plan of one reply of a recorded session, which writes
//! nothing to its log.

use harness_core::*;
use harness_host::*;
use harness_log::{SessionMeta, SessionStore};

/// `events` with every `session.start` naming the built-in `chat` at the
/// version the harness ships.
fn on_chat(mut events: Vec<SessionEvent>) -> Vec<SessionEvent> {
    let (_, parsed) = harness_preset::builtin("chat").expect("a built-in");
    let version = parsed.preset.expect("it parses").reference.version;
    for e in &mut events {
        if let Event::SessionStart(s) = &mut e.event {
            s.preset.version = version;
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

// T-KIT-16-4
#[test]
fn read_aloud_writes_nothing_to_the_log() {
    let all = on_chat(harness_testkit::fixtures::chat_basic().events);
    let id = all[0].session.clone();
    // The first session only; its forks are sessions of their own.
    let events: Vec<SessionEvent> = all.into_iter().filter(|e| e.session == id).collect();
    let m = MemoryHost::new();
    m.block_on(m.store.append(&id, &events)).unwrap();
    m.block_on(SessionStore::put_meta(&*m.store, &row(&events)))
        .unwrap();
    assert_eq!(m.block_on(m.host.recover()), Ok(1));
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let replies: Vec<Seq> = (events.iter())
        .filter(|e| e.session == id && matches!(e.event, Event::Assistant(_)))
        .map(|e| e.seq)
        .collect();
    assert!(replies.len() >= 3, "{replies:?}");
    let before = m.store.events(&id);
    let plan = m
        .block_on(m.host.read_aloud_plan(&a, &id, replies[1]))
        .unwrap();
    assert!(!plan.text.is_empty());
    assert_eq!(plan.segments.first().map(|r| r.start), Some(0));
    assert_eq!(plan.segments.last().map(|r| r.end), Some(plan.text.len()));
    assert_eq!(
        plan.estimate_ms,
        harness_core::speech_text::speech_estimate_ms(&plan.text)
    );
    let after = m.store.events(&id);
    assert_eq!(after.len(), before.len());
    assert_eq!(
        serde_json::to_string(&after).unwrap(),
        serde_json::to_string(&before).unwrap()
    );
    // A user message is not a reply.
    let user = (events.iter())
        .find(|e| matches!(e.event, Event::User(_)))
        .map(|e| e.seq)
        .unwrap();
    let not = m.block_on(m.host.read_aloud_plan(&a, &id, user));
    assert_eq!(not, Err(HostError::NotFound));
    // The owner only: the shell and another app are refused.
    let shell = m.caller(&m.shell_token());
    let other = m.caller(&m.app_token("notes", AppKind::FirstParty));
    let plan = |c: &Caller| m.block_on(m.host.read_aloud_plan(c, &id, replies[1]));
    assert_eq!(plan(&shell), Err(HostError::Unauthorized));
    assert_eq!(plan(&other), Err(HostError::NotFound));
}
