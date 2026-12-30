// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Persistence at the boundary between admitting a helper and starting it.

mod common_agents;
mod gated;

use common_agents::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::{HostError, MemoryHost};
use harness_log::{MemoryStore, SessionMeta, SessionStore, StoreError};
use std::sync::{atomic::Ordering::SeqCst, Arc};

struct Disk(Arc<MemoryStore>, Option<Arc<gated::Gate>>);

impl SessionStore for Disk {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            if events
                .iter()
                .any(|e| matches!(&e.event, Event::SessionStart(s) if s.parent.is_some()))
            {
                let Some(gate) = &self.1 else {
                    return Err(StoreError::Backend("append fault".into()));
                };
                gated::Until(gate.clone()).await;
            }
            self.0.append(session, events).await
        })
    }
    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
        self.0.read(session, after, limit)
    }
    fn put_meta<'a>(&'a self, meta: &'a SessionMeta) -> BoxFuture<'a, Result<(), StoreError>> {
        self.0.put_meta(meta)
    }
    fn get_meta<'a>(
        &'a self,
        session: &'a SessionId,
    ) -> BoxFuture<'a, Result<Option<SessionMeta>, StoreError>> {
        self.0.get_meta(session)
    }
    fn list_meta<'a>(
        &'a self,
        owner: Option<&'a AppId>,
        after: Option<&'a SessionId>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
        self.0.list_meta(owner, after, limit)
    }
    fn purge<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<u64, StoreError>> {
        self.0.purge(sessions)
    }
}

fn starting(gate: Option<Arc<gated::Gate>>) -> (Bench, SessionId, CallId) {
    let builder = MemoryHost::builder().store_over(move |store| Arc::new(Disk(store, gate)));
    let b = configured(&[], "", None, builder);
    let s = b.create();
    b.m.model.calls(&[(
        "delegate_task",
        r#"{"task":"Read the files","title":"Read"}"#,
    )]);
    b.child_hangs();
    b.m.model.text("I will finish it myself.");
    b.send(&s, "Ask a helper.");
    let call =
        b.m.log(&s)
            .into_iter()
            .find_map(|e| match e.event {
                Event::ToolCall(c) => Some(c.call),
                _ => None,
            })
            .unwrap();
    (b, s, call)
}

fn finished(b: &Bench, s: &SessionId, call: &CallId, code: &str) {
    let result = b.results(s).pop().expect("delegate returned");
    assert_eq!(result.error.unwrap().code, code);
    assert_eq!(b.count(s, "turn.end"), 1);
    assert!(matches!(
        b.m.block_on(b.m.host.stop_child(&b.app, s, call)),
        Err(HostError::NotFound)
    ));
}

#[test]
fn failed_child_append_releases_the_run() {
    let (b, s, call) = starting(None);
    finished(&b, &s, &call, "delegate.failed");
}

#[test]
fn stop_while_saving_prevents_the_first_turn() {
    let gate = Arc::new(gated::Gate::default());
    let (b, s, call) = starting(Some(gate.clone()));
    b.m.block_on(b.m.host.stop_child(&b.app, &s, &call))
        .unwrap();
    gate.store(true, SeqCst);
    b.m.run();
    finished(&b, &s, &call, "delegate.stopped");
    let child = b.children().pop().unwrap();
    assert_eq!(b.count(&child, "session.start"), 1);
    for kind in ["user", "turn.start", "step.start"] {
        assert_eq!(b.count(&child, kind), 0, "{kind}");
    }
}
