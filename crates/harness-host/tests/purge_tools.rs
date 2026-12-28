// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A purge and an engine tool that is running when it comes: the tool is
//! stopped where it waits, the purge waits for that, and nothing the tool
//! would have written afterwards is left for a session no purge lists.

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::future::poll_fn;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// Stands in for a tool that writes: it waits until it is let through,
/// then keeps a blob for its session.
struct SlowWrite {
    spec: ToolSpec,
    blobs: Mutex<Option<Arc<MemoryBlobs>>>,
    started: AtomicBool,
    open: AtomicBool,
    waiting: Mutex<Option<Waker>>,
    wrote: Mutex<Option<BlobId>>,
}

impl SlowWrite {
    fn let_through(&self) {
        self.open.store(true, SeqCst);
        if let Some(w) = self.waiting.lock().unwrap().take() {
            w.wake();
        }
    }
}

impl Tool for SlowWrite {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn call<'a>(&'a self, _input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            self.started.store(true, SeqCst);
            poll_fn(|task| {
                *self.waiting.lock().unwrap() = Some(task.waker().clone());
                match self.open.load(SeqCst) {
                    true => Poll::Ready(()),
                    false => Poll::Pending,
                }
            })
            .await;
            let blobs = self.blobs.lock().unwrap().clone().unwrap();
            let put = blobs.put(&cx.app, &cx.session, "text/plain", b"kept".to_vec());
            *self.wrote.lock().unwrap() = put.await.ok();
            ToolOutput::Done(ToolDone::ok("written"))
        })
    }
}

/// A host whose `now` tool is the slow write.
fn rig() -> (MemoryHost, Arc<SlowWrite>, Caller) {
    let mut cfg = memory_config();
    let at = cfg.tools.iter().position(|t| t.spec().name == "now");
    let spec = cfg.tools.remove(at.unwrap()).spec();
    let tool = Arc::new(SlowWrite {
        spec,
        blobs: Mutex::new(None),
        started: AtomicBool::new(false),
        open: AtomicBool::new(false),
        waiting: Mutex::new(None),
        wrote: Mutex::new(None),
    });
    cfg.tools.push(tool.clone());
    let m = MemoryHost::with(cfg);
    *tool.blobs.lock().unwrap() = Some(m.blobs.clone());
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    (m, tool, a)
}

fn call_it(m: &MemoryHost, a: &Caller) -> SessionId {
    let made = m
        .host
        .create_session(a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    m.model.calls(&[("now", "{}")]);
    let input = Input {
        content: vec![Block::text("Write it down.")],
        client_ref: None,
        user_action: None,
        screen: false,
    };
    m.block_on(m.host.send(a, &s, input)).unwrap();
    s
}

#[test]
fn a_tool_running_when_a_purge_comes_writes_nothing_after_it() {
    let (m, tool, a) = rig();
    let s = call_it(&m, &a);
    assert!(tool.started.load(SeqCst), "the tool is running");
    // The purge ends while the tool still waits: it stopped the tool.
    let report = m.block_on(m.host.purge(&Caller::shell(), &a.owner()));
    assert_eq!(report.unwrap().sessions, 1);
    assert!(m.log(&s).is_empty());
    // What the tool waited for comes after the purge: it is not there
    // any more to write.
    tool.let_through();
    m.run();
    let wrote = tool.wrote.lock().unwrap().clone();
    assert_eq!(wrote, None, "a blob was kept for a purged session");
    assert!(m.log(&s).is_empty());
    let audit = m.block_on(m.host.activity(&Caller::shell(), None));
    assert_eq!(audit.unwrap(), Vec::new());
}

#[test]
fn a_tool_that_ends_before_a_purge_is_purged_with_its_session() {
    let (m, tool, a) = rig();
    let s = call_it(&m, &a);
    tool.let_through();
    m.run();
    let blob = tool.wrote.lock().unwrap().clone().expect("the tool wrote");
    let results = m
        .log(&s)
        .into_iter()
        .filter(|e| e.event.type_name() == "tool.result");
    assert_eq!(results.count(), 1);
    let report = m.block_on(m.host.purge(&Caller::shell(), &a.owner()));
    assert_eq!(report.unwrap().blobs, 1);
    assert!(m.block_on(m.blobs.get(&blob)).is_err());
}

#[test]
fn a_purge_dropped_while_it_waits_for_a_tool_leaves_no_session_held() {
    let (m, tool, a) = rig();
    let s = call_it(&m, &a);
    let mut sub = m.block_on(m.host.subscribe(&a, &s, 0)).unwrap();
    // The purge has stopped the session and waits for the tool to stop
    // when its caller gives up on it.
    let mut purge = m.host.purge(&Caller::shell(), &a.owner());
    let mut cx = Context::from_waker(Waker::noop());
    assert!(purge.as_mut().poll(&mut cx).is_pending());
    drop(purge);
    m.run();
    // The stopped session is not left held: its subscribers end once
    // they have read the log, which the store still has, with the turn
    // the purge cancelled.
    let log = m.log(&s);
    assert!(!log.is_empty());
    for _ in 0..log.len() {
        assert!(m.block_on(sub.next()).is_some());
    }
    assert_eq!(m.block_on(sub.next()), None);
    // The tool stays stopped, and writes nothing later.
    tool.let_through();
    m.run();
    assert_eq!(tool.wrote.lock().unwrap().clone(), None);
    assert_eq!(m.log(&s), log);
    // The app is let in again: the session loads from the store, and
    // the next purge takes it.
    assert!(m.block_on(m.host.open_session(&a, &s)).is_ok());
    let report = m.block_on(m.host.purge(&Caller::shell(), &a.owner()));
    assert_eq!(report.unwrap().sessions, 1);
    assert!(m.log(&s).is_empty());
    assert_eq!(
        m.block_on(m.host.open_session(&a, &s)).err(),
        Some(HostError::NotFound)
    );
}
