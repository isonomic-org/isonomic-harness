// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The addresses a session's person wrote, as the host keeps them while
//! the session runs: always the ones in the messages of its log.

use crate::*;
use harness_core::*;
use harness_loop::{Input as LoopInput, Output};
use harness_toolkit::web::{FakeEgress, WebKit};
use harness_tools::Kit;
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
        user_action: None,
        screen: false,
    }
}

/// What a host that loads the session from its log would keep.
fn from_log(m: &MemoryHost, s: &SessionId, path: &str) -> bool {
    let kit = WebKit::new(Arc::new(FakeEgress::new()), None);
    kit.open(s, None, &m.log(s));
    kit.wrote(s, &format!("{SITE}/{path}"))
}

fn wrote(m: &MemoryHost, s: &SessionId, path: &str) -> bool {
    let kits = &m.host.0.kits;
    let web = kits
        .iter()
        .find_map(|k| k.as_any()?.downcast_ref::<WebKit>());
    web.unwrap().wrote(s, &format!("{SITE}/{path}"))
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
        memory: None,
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

/// A kit that keeps what it hears.
#[derive(Default)]
struct Ears(std::sync::Mutex<Vec<(SessionId, Vec<Block>)>>);

impl Kit for Ears {
    fn name(&self) -> &'static str {
        "ears"
    }

    fn tools(
        &self,
        _: &AppId,
        _: &SessionId,
        _: &SessionClass,
    ) -> Vec<Arc<dyn harness_tools::Tool>> {
        Vec::new()
    }

    fn forget<'a>(
        &'a self,
        _: &'a [SessionId],
    ) -> harness_core::future::BoxFuture<'a, Result<(), String>> {
        harness_core::future::ready(Ok(()))
    }

    fn heard(&self, session: &SessionId, content: &[Block]) {
        let mut heard = self.0.lock().unwrap();
        heard.push((session.clone(), content.to_vec()));
    }
}

#[test]
fn a_kit_hears_what_the_web_kit_hears_and_nothing_else() {
    let web = WebKit::new(Arc::new(FakeEgress::new()), None);
    let ears = Arc::new(Ears::default());
    let m = MemoryHost::builder()
        .kit(web.clone())
        .kit(ears.clone())
        .build();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();

    // A message of two parts; a tool's result and the model's words, one
    // with an address of its own.
    m.model.calls(&[("now", "{}")]);
    m.model.text(&format!("See {SITE}/model."));
    let first = Input {
        content: vec![
            Block::text(format!("Read {SITE}/first.")),
            Block::text("And this."),
        ],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(&a, &s, first)).unwrap();

    // A message waiting behind a running turn is heard once it is logged.
    let inner = m.host.0.clone();
    let slot = inner.slot(&s).unwrap();
    let user = |text: String| LoopInput::User {
        memory: None,
        content: vec![Block::text(text)],
        context: None,
    };
    inner.feed(&slot, user("Hi".into()));
    inner.feed(&slot, user(format!("Read {SITE}/queued.")));
    let waiting = ears.0.lock().unwrap().len();
    m.block_on(inner.apply(&slot, LoopInput::Tick));

    // A message to a failed session is not heard.
    m.inject_panic(&s);
    let lost = m.host.send(&a, &s, says(&format!("Read {SITE}/lost.")));
    let _ = m.block_on(lost);
    let late = m.host.send(&a, &s, says(&format!("Read {SITE}/late.")));
    assert_eq!(m.block_on(late), Err(HostError::SessionFailed));

    let sent: Vec<(SessionId, Vec<Block>)> = m
        .log(&s)
        .into_iter()
        .filter_map(|e| match e.event {
            Event::User(u) => Some((s.clone(), u.content)),
            _ => None,
        })
        .collect();
    assert_eq!(sent.len(), 3);
    assert_eq!(
        waiting, 2,
        "the queued message is not heard before its event"
    );
    assert_eq!(*ears.0.lock().unwrap(), sent);
    // The web kit learned from exactly those messages.
    for (path, heard) in [
        ("first", true),
        ("queued", true),
        ("model", false),
        ("lost", false),
        ("late", false),
    ] {
        assert_eq!(web.wrote(&s, &format!("{SITE}/{path}")), heard, "{path}");
    }
}
