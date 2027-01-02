// Copyright 2027 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Exercise the real session tool, loop, watchdog, owner filter and log.
//! Only the index response is held until the manual clock moves.

use crate::exec::lock;
use crate::*;
use harness_core::future::BoxFuture;
use harness_core::search::{SessionHits, SessionQuery};
use harness_core::*;
use harness_log::{MemoryStore, SessionMeta, SessionStore, StoreError};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::task::Poll;

#[derive(Default)]
struct Gate {
    ready: AtomicBool,
    error: AtomicBool,
    pending: AtomicUsize,
}

struct Waiting<'a>(&'a Gate);
impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.pending.fetch_sub(1, SeqCst);
    }
}

struct Index {
    inner: Arc<MemoryStore>,
    gate: Arc<Gate>,
}
impl SessionStore for Index {
    fn search<'a>(&'a self, q: &'a SessionQuery) -> BoxFuture<'a, Result<SessionHits, StoreError>> {
        assert_eq!(q.owner, Some(AppId::from("chat")));
        let answer = self.inner.search(q);
        Box::pin(async move {
            self.gate.pending.fetch_add(1, SeqCst);
            let _waiting = Waiting(&self.gate);
            std::future::poll_fn(|_| {
                if self.gate.ready.load(SeqCst) {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            })
            .await;
            if self.gate.error.load(SeqCst) {
                return Err(StoreError::Backend("offline".into()));
            }
            let mut found = answer.await?;
            if let Some(first) = found.hits.first_mut() {
                first.untrusted = true;
            }
            Ok(found)
        })
    }
    fn append<'a>(
        &'a self,
        id: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        self.inner.append(id, events)
    }
    fn read<'a>(
        &'a self,
        id: &'a SessionId,
        seq: Seq,
        n: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
        self.inner.read(id, seq, n)
    }
    fn put_meta<'a>(&'a self, m: &'a SessionMeta) -> BoxFuture<'a, Result<(), StoreError>> {
        self.inner.put_meta(m)
    }
    fn get_meta<'a>(
        &'a self,
        id: &'a SessionId,
    ) -> BoxFuture<'a, Result<Option<SessionMeta>, StoreError>> {
        self.inner.get_meta(id)
    }
    fn list_meta<'a>(
        &'a self,
        a: Option<&'a AppId>,
        id: Option<&'a SessionId>,
        n: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
        self.inner.list_meta(a, id, n)
    }
    fn purge<'a>(&'a self, ids: &'a [SessionId]) -> BoxFuture<'a, Result<u64, StoreError>> {
        self.inner.purge(ids)
    }
}

const PRESET: &str = r#"
id = "mem"
version = 1
class = "interactive"
[persona]
prompt = "You help."
[model]
id = "local:scripted"
[memory]
enabled = true
[limits]
tokens = 100000
steps = 8
wall_ms = 60000
[policy]
hang_ms = 30000
[post_turn]
title = "off"
"#;
struct Rig {
    m: MemoryHost,
    gate: Arc<Gate>,
    app: Caller,
    session: SessionId,
}

fn say(m: &MemoryHost, app: &Caller, id: &SessionId, text: &str) {
    let input = Input {
        content: vec![Block::text(text)],
        client_ref: None,
        user_action: None,
    };
    m.block_on(m.host.send(app, id, input)).unwrap();
}

impl Rig {
    fn new() -> Self {
        let gate = Arc::new(Gate::default());
        let timer = gate.clone();
        let m = MemoryHost::builder()
            .store_over(move |inner| Arc::new(Index { inner, gate: timer }))
            .build();
        let setup = |owner: &str| {
            let a = m.caller(&m.app_token(owner, AppKind::FirstParty));
            m.scopes.set_memory(
                &AppId::from(owner),
                Some(MemoryGrant {
                    user: UserMemory::Read,
                    app: true,
                }),
            );
            m.block_on(m.host.put_preset(&a, PRESET.to_owned()))
                .unwrap();
            a
        };
        let app = setup("chat");
        let other = setup("other");
        let create = |who: &Caller| {
            m.block_on(
                m.host
                    .create_session(who, &PresetId::from("mem"), CreateOptions::default()),
            )
            .unwrap()
        };
        for (who, text) in [
            (&app, "Orchid earlier"),
            (&app, "Orchid newer"),
            (&other, "Orchid unrelated"),
        ] {
            say(&m, who, &create(who), text);
            m.advance(1);
        }
        let session = create(&app);
        Self {
            m,
            gate,
            app,
            session,
        }
    }
    fn search(&self, word: &str) {
        let arg = format!(r#"{{"query":"{word}"}}"#);
        self.m.model.calls(&[("session_search", &arg)]);
        say(&self.m, &self.app, &self.session, "Look it up.");
    }
    fn results(&self) -> Vec<ToolResult> {
        self.m
            .log(&self.session)
            .into_iter()
            .filter_map(|e| match e.event {
                Event::ToolResult(r) => Some(r),
                _ => None,
            })
            .collect()
    }
    fn release(&self, elapsed: u64) {
        self.gate.ready.store(true, SeqCst);
        self.m.advance(elapsed);
    }
    fn settled(&self) {
        let slot = self.m.host.0.slot(&self.session).unwrap();
        assert_eq!(self.gate.pending.load(SeqCst), 0);
        assert!(lock(&slot.calls).is_empty());
        assert!(lock(&self.m.host.0.state)
            .handles
            .iter()
            .all(|h| h.finished()));
    }
    fn clean(&self) {
        self.settled();
        let slot = self.m.host.0.slot(&self.session).unwrap();
        let flags = lock(&slot.lp).flags();
        assert!(!flags.private && !flags.untrusted);
        let log = serde_json::to_string(&self.m.log(&self.session)).unwrap();
        assert!(!log.contains("Orchid"));
    }
}

fn code(r: &ToolResult) -> &str {
    &r.error.as_ref().unwrap().code
}

#[test]
fn ready_before_the_limit_keeps_order_owner_and_source_flags() {
    let r = Rig::new();
    r.search("orchid");
    assert_eq!(r.gate.pending.load(SeqCst), 1);
    r.release(9_999);
    r.settled();
    let results = r.results();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].outcome, ToolOutcome::Ok);
    let text = serde_json::to_string(&results[0].content).unwrap();
    assert!(text.find("newer").unwrap() < text.find("earlier").unwrap());
    assert!(!text.contains("unrelated"));
    let slot = r.m.host.0.slot(&r.session).unwrap();
    let flags = lock(&slot.lp).flags();
    assert!(flags.private && flags.untrusted);
}

#[test]
fn the_limit_drops_the_index_once_and_the_next_search_works() {
    let r = Rig::new();
    r.search("orchid");
    r.m.advance(9_999);
    assert!(r.results().is_empty());
    assert_eq!(r.gate.pending.load(SeqCst), 1);
    r.m.advance(1);
    assert_eq!(r.results().len(), 1);
    assert_eq!(code(&r.results()[0]), "sessions.slow");
    r.clean();
    r.release(1);
    assert_eq!(r.results().len(), 1);
    r.clean();
    r.search("orchid");
    assert_eq!(r.results().len(), 2);
    assert_eq!(r.results()[1].outcome, ToolOutcome::Ok);
    r.settled();
}

#[test]
fn an_answer_ready_at_the_deadline_is_too_late() {
    let r = Rig::new();
    r.search("orchid");
    r.release(10_000);
    assert_eq!(code(&r.results()[0]), "sessions.slow");
    r.clean();
}

#[test]
fn empty_and_unavailable_are_distinct() {
    let r = Rig::new();
    r.release(0);
    r.search("absent");
    assert_eq!(code(&r.results()[0]), "sessions.none");
    r.gate.error.store(true, SeqCst);
    r.search("orchid");
    assert_eq!(code(&r.results()[1]), "sessions.unavailable");
    r.clean();
}

#[test]
fn user_cancel_drops_the_index_before_the_limit() {
    let r = Rig::new();
    r.search("orchid");
    assert_eq!(r.gate.pending.load(SeqCst), 1);
    r.m.block_on(r.m.host.cancel(&r.app, &r.session)).unwrap();
    r.clean();
    r.release(10_001);
    assert_eq!(r.results().len(), 1);
    assert_eq!(r.results()[0].outcome, ToolOutcome::Cancelled);
    r.clean();
}

#[test]
fn a_shorter_tool_deadline_wins_and_drops_the_index() {
    let r = Rig::new();
    r.search("orchid");
    let slot = r.m.host.0.slot(&r.session).unwrap();
    // Supply a shorter enclosing deadline on the real running call.
    let spec = slot
        .cfg
        .tools
        .iter()
        .find(|s| s.name == "session_search")
        .unwrap();
    lock(&slot.calls).values_mut().next().unwrap().timing =
        crate::deadline::Timing::arm(spec, Some(1000), r.m.clock.now_ms());
    r.m.advance(1000);
    r.clean();
    r.release(10_001);
    assert_eq!(r.results().len(), 1);
    assert_eq!(r.results()[0].outcome, ToolOutcome::Timeout);
    assert_eq!(code(&r.results()[0]), "tool.timeout");
    r.clean();
}
