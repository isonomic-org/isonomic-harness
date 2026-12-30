// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A host whose `now` tool answers only when a test opens its gate, with a
//! 30 s deadline of its own.

#![allow(dead_code)]

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_host::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// The `now` tool, with a 30 s deadline, that answers once `go` is set.
struct Slow {
    spec: ToolSpec,
    go: Arc<Gate>,
}

/// Open once set; the task waiting on it is woken then.
#[derive(Default)]
pub struct Gate {
    open: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl Gate {
    pub fn store(&self, on: bool, order: std::sync::atomic::Ordering) {
        self.open.store(on, order);
        if let Some(w) = self.waker.lock().unwrap().take() {
            w.wake();
        }
    }
}

struct Until(Arc<Gate>);

impl Future for Until {
    type Output = ();
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0.open.load(SeqCst) {
            return Poll::Ready(());
        }
        *self.0.waker.lock().unwrap() = Some(cx.waker().clone());
        Poll::Pending
    }
}

impl Tool for Slow {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }
    fn call<'a>(&'a self, _: &'a Value, _: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        let go = self.go.clone();
        Box::pin(async move {
            Until(go).await;
            ToolOutput::Done(ToolDone::ok("late"))
        })
    }
    fn timeout_ms(&self, _: &Value, _: &harness_tools::ToolCtx) -> Option<u64> {
        Some(30_000)
    }
}

pub fn rig(effects: Vec<Effect>) -> (MemoryHost, Arc<Gate>, Caller, SessionId) {
    let mut cfg = memory_config();
    let at = cfg
        .tools
        .iter()
        .position(|t| t.spec().name == "now")
        .unwrap();
    let mut spec = cfg.tools.remove(at).spec();
    spec.effects = effects;
    let go = Arc::new(Gate::default());
    cfg.tools.push(Arc::new(Slow {
        spec,
        go: go.clone(),
    }));
    let m = MemoryHost::with(cfg);
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    (m, go, a, s)
}

pub fn say(t: &str) -> Input {
    Input {
        content: vec![Block::text(t)],
        client_ref: None,
        user_action: None,
        screen: false,
    }
}

pub fn results(m: &MemoryHost, s: &SessionId) -> Vec<ToolResult> {
    let all = m.log(s).into_iter().filter_map(|e| match e.event {
        Event::ToolResult(r) => Some(r),
        _ => None,
    });
    all.collect()
}
