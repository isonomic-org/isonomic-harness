// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Engine tool calls that never return: a cancel, a shutdown or the
//! watchdog ends their task, its handle goes, and the session goes on.

use crate::exec::lock;
use crate::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_tools::{Tool, ToolCtx, ToolOutput};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;

/// A tool that never answers. It counts the calls it started and the
/// ones whose run was dropped.
struct Never {
    spec: ToolSpec,
    started: AtomicUsize,
    dropped: Arc<AtomicUsize>,
}

struct Dropped(Arc<AtomicUsize>);

impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.fetch_add(1, SeqCst);
    }
}

impl Tool for Never {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn call<'a>(&'a self, _input: &'a Value, _cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        self.started.fetch_add(1, SeqCst);
        let guard = Dropped(self.dropped.clone());
        Box::pin(async move {
            let _guard = guard;
            std::future::pending().await
        })
    }
}

/// A host whose `now` tool never answers.
fn rig() -> (MemoryHost, Arc<Never>, Caller, SessionId) {
    let mut cfg = memory_config();
    let at = cfg.tools.iter().position(|t| t.spec().name == "now");
    let spec = cfg.tools.remove(at.unwrap()).spec();
    let tool = Arc::new(Never {
        spec,
        started: AtomicUsize::new(0),
        dropped: Arc::new(AtomicUsize::new(0)),
    });
    cfg.tools.push(tool.clone());
    let m = MemoryHost::with(cfg);
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    (m, tool, a, s)
}

fn text(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

/// Handles of tasks not yet over.
fn running(m: &MemoryHost) -> usize {
    let st = lock(&m.host.0.state);
    st.handles.iter().filter(|h| !h.finished()).count()
}

fn last_end(m: &MemoryHost, s: &SessionId) -> Option<TurnEnd> {
    m.log(s).into_iter().rev().find_map(|e| match e.event {
        Event::TurnEnd(t) => Some(t),
        _ => None,
    })
}

fn results(m: &MemoryHost, s: &SessionId) -> Vec<ToolResult> {
    let log = m.log(s);
    let r = log.into_iter().filter_map(|e| match e.event {
        Event::ToolResult(r) => Some(r),
        _ => None,
    });
    r.collect()
}

/// Start a turn whose call never answers, and check it waits on it.
fn stuck(m: &MemoryHost, a: &Caller, s: &SessionId, tool: &Never) {
    m.model.calls(&[("now", "{}")]);
    m.block_on(m.host.send(a, s, text("What time is it?")))
        .unwrap();
    m.run();
    assert_eq!(tool.started.load(SeqCst), 1);
    assert_eq!(running(m), 1, "the call's task waits on the tool");
    assert_eq!(lock(&m.host.0.slot(s).unwrap().calls).len(), 1);
}

/// The call's task is over and nothing of it is kept.
fn given_up(m: &MemoryHost, s: &SessionId, tool: &Never) {
    assert_eq!(running(m), 0, "the call's task ended");
    assert_eq!(tool.dropped.load(SeqCst), 1, "the tool's run was dropped");
    assert!(lock(&m.host.0.slot(s).unwrap().calls).is_empty());
}

/// The session goes on: the next turn runs, and the old handles go.
fn goes_on(m: &MemoryHost, a: &Caller, s: &SessionId) {
    m.model.text("Here.");
    m.block_on(m.host.send(a, s, text("Again?"))).unwrap();
    m.run();
    assert_eq!(last_end(m, s).unwrap().stop, TurnStop::Done);
    assert!(lock(&m.host.0.state).handles.len() <= 2);
}

#[test]
fn a_cancelled_call_that_never_returns_is_given_up() {
    let (m, tool, a, s) = rig();
    stuck(&m, &a, &s, &tool);
    m.block_on(m.host.cancel(&a, &s)).unwrap();
    m.run();
    assert_eq!(last_end(&m, &s).unwrap().stop, TurnStop::Cancelled);
    let r = results(&m, &s);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].outcome, ToolOutcome::Cancelled);
    given_up(&m, &s, &tool);
    goes_on(&m, &a, &s);
}

#[test]
fn a_call_still_running_at_shutdown_is_given_up() {
    let (m, tool, a, s) = rig();
    stuck(&m, &a, &s, &tool);
    m.block_on(m.host.shutdown());
    m.run();
    let r = results(&m, &s);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].outcome, ToolOutcome::Cancelled);
    given_up(&m, &s, &tool);
}

#[test]
fn a_call_the_watchdog_gives_up_on_times_out_and_the_turn_goes_on() {
    let (m, tool, a, s) = rig();
    stuck(&m, &a, &s, &tool);
    m.model.text("The clock did not answer.");
    // Past the preset's hang time: the call is given up with a timeout
    // the model reads, and the session stays open.
    m.advance(5_000);
    m.advance(10_000);
    let r = results(&m, &s);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].outcome, ToolOutcome::Error);
    assert_eq!(r[0].error.as_ref().unwrap().code, "tool.timeout");
    assert_eq!(last_end(&m, &s).unwrap().stop, TurnStop::Done);
    given_up(&m, &s, &tool);
    goes_on(&m, &a, &s);
}
