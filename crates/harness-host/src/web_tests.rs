// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The addresses a session's person wrote, as the host keeps them while
//! the session runs: always the ones in the messages of its log.

use crate::web::WebKits;
use crate::*;
use harness_core::*;
use harness_loop::{Input as LoopInput, Output};
use harness_toolkit::web::FakeEgress;
use std::sync::Arc;

const SITE: &str = "https://example.org";

fn deps() -> WebDeps {
    WebDeps {
        egress: Some(Arc::new(FakeEgress::new())),
        ..WebDeps::default()
    }
}

fn rig() -> (MemoryHost, Caller, SessionId) {
    let m = MemoryHost::with_web(memory_config(), None, None, deps());
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    (m, a, s)
}

fn says(text: &str) -> Input {
    Input {
        content: vec![Block::text(text)],
        client_ref: None,
    }
}

/// What a host that loads the session from its log would keep.
fn from_log(m: &MemoryHost, s: &SessionId, path: &str) -> bool {
    let kits = WebKits::new(&deps());
    kits.replay(s, &m.log(s));
    kits.wrote(s, &format!("{SITE}/{path}"))
}

fn wrote(m: &MemoryHost, s: &SessionId, path: &str) -> bool {
    m.host.0.web.wrote(s, &format!("{SITE}/{path}"))
}

#[test]
fn a_message_that_is_not_accepted_gives_its_addresses_nothing() {
    let (m, a, s) = rig();
    let sent = m.host.send(&a, &s, says(&format!("Read {SITE}/first.")));
    m.block_on(sent).unwrap();
    assert!(wrote(&m, &s, "first"));

    // The loop panics on the next message: it was never taken in.
    m.inject_panic(&s);
    let lost = m.host.send(&a, &s, says(&format!("Read {SITE}/lost.")));
    let _ = m.block_on(lost);
    assert!(!wrote(&m, &s, "lost"));
    // The session has failed: a message to it is refused.
    let late = m.host.send(&a, &s, says(&format!("Read {SITE}/late.")));
    assert_eq!(m.block_on(late), Err(HostError::SessionFailed));
    assert!(!wrote(&m, &s, "late"));

    // What is kept is what the log gives, address by address.
    for path in ["first", "lost", "late"] {
        assert_eq!(wrote(&m, &s, path), from_log(&m, &s, path), "{path}");
    }
    assert!(from_log(&m, &s, "first"));
}

#[test]
fn a_message_waiting_behind_a_turn_counts_once_it_is_in_the_log() {
    let (m, _, s) = rig();
    let inner = m.host.0.clone();
    let slot = inner.slot(&s).unwrap();
    let user = |text: String| LoopInput::User {
        content: vec![Block::text(text)],
        context: None,
    };
    // A turn is running; the next message waits behind it.
    let outs = inner.feed(&slot, user("Hi".into()));
    assert!(outs.iter().any(|o| matches!(o, Output::Request { .. })));
    let outs = inner.feed(&slot, user(format!("Read {SITE}/queued.")));
    assert!(outs.is_empty(), "nothing is logged for it yet");
    assert!(!wrote(&m, &s, "queued"));
    assert!(!from_log(&m, &s, "queued"));

    // The turn ends, the message is taken in and logged: now it counts.
    m.block_on(inner.apply(&slot, LoopInput::Tick));
    let users = |m: &MemoryHost| {
        let log = m.log(&s).into_iter();
        log.filter(|e| matches!(e.event, Event::User(_))).count()
    };
    assert_eq!(users(&m), 2);
    assert!(wrote(&m, &s, "queued"));
    assert!(from_log(&m, &s, "queued"));
}
