// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A turn's snapshot of the connections: a fetch that started before the
//! held one's, finishing late, does not take its place.

use harness_core::future::BoxFuture;
use harness_core::*;
use harness_toolkit::services::{Connection, Connections};
use harness_toolkit::ConnectorsKit;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

/// Its first listing waits until `open` is set; each listing names its
/// own connection, `c1`, `c2` and so on.
#[derive(Default)]
struct Slow {
    open: Arc<AtomicBool>,
    lists: AtomicUsize,
}

impl Connections for Slow {
    fn list(&self, _: &AppId) -> BoxFuture<'_, Vec<Connection>> {
        let n = self.lists.fetch_add(1, SeqCst) + 1;
        let open = self.open.clone();
        Box::pin(std::future::poll_fn(move |_| {
            if n > 1 || open.load(SeqCst) {
                let handle = format!("c{n}");
                Poll::Ready(vec![Connection::new(&handle, "Mail", &[])])
            } else {
                Poll::Pending
            }
        }))
    }

    fn call(
        &self,
        _: &AppId,
        _: &str,
        _: &str,
        _: Value,
    ) -> BoxFuture<'_, Result<Value, harness_toolkit::services::ServiceError>> {
        Box::pin(async { Ok(Value::Null) })
    }
}

fn poll(f: &mut BoxFuture<'static, ()>) -> bool {
    let mut cx = Context::from_waker(Waker::noop());
    f.as_mut().poll(&mut cx).is_ready()
}

#[test]
fn an_earlier_turns_late_fetch_keeps_the_current_turns_snapshot() {
    let svc = Arc::new(Slow::default());
    let kit = ConnectorsKit::new(svc.clone());
    let (app, s) = (AppId::from("chat"), SessionId::new("ses_1"));
    let (t1, t2) = (TurnId::new("trn_0001"), TurnId::new("trn_0002"));
    let mut early = kit.prime(app.clone(), s.clone(), t1.clone());
    assert!(!poll(&mut early), "the first fetch waits");
    let mut current = kit.prime(app, s.clone(), t2.clone());
    assert!(poll(&mut current));
    assert!(kit.known(&s, &t2, "c2").is_some());
    svc.open.store(true, SeqCst);
    assert!(poll(&mut early), "the late fetch ends");
    assert!(kit.known(&s, &t2, "c2").is_some(), "this turn's view stays");
    assert!(kit.known(&s, &t1, "c1").is_none());
}
