// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The recording mark is set and cleared in the order the host asks: each
//! change takes a ticket when it is asked and waits for its turn, so a
//! clear asked after a set never runs before it. A change given up before
//! its turn (its task dropped) passes its turn on.

use crate::exec::lock;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

/// The order of the mark's changes.
#[derive(Default)]
pub(crate) struct Marks {
    next: AtomicU64,
    serving: Mutex<Serving>,
}

#[derive(Default)]
struct Serving {
    now: u64,
    /// Tickets given up before their turn.
    skipped: BTreeSet<u64>,
    waiting: Vec<Waker>,
}

/// One change's place in the order; its turn ends when it is dropped.
pub(crate) struct Ticket {
    marks: Arc<Marks>,
    n: u64,
}

impl Marks {
    /// A place in the order, taken now.
    pub(crate) fn ticket(self: &Arc<Self>) -> Ticket {
        let n = self.next.fetch_add(1, SeqCst);
        Ticket {
            marks: self.clone(),
            n,
        }
    }
}

impl Ticket {
    /// Wait until every change asked before this one is done.
    pub(crate) async fn turn(&self) {
        std::future::poll_fn(|cx| {
            let mut s = lock(&self.marks.serving);
            if s.now == self.n {
                return Poll::Ready(());
            }
            s.waiting.push(cx.waker().clone());
            Poll::Pending
        })
        .await
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut s = lock(&self.marks.serving);
        if s.now != self.n {
            s.skipped.insert(self.n);
            return;
        }
        // On to the next change that was not given up.
        loop {
            s.now += 1;
            let now = s.now;
            if !s.skipped.remove(&now) {
                break;
            }
        }
        let waiting = std::mem::take(&mut s.waiting);
        drop(s);
        waiting.into_iter().for_each(Waker::wake);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::task::Context;

    fn ready(t: &Ticket) -> bool {
        let mut f = std::pin::pin!(t.turn());
        f.as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_ready()
    }

    #[test]
    fn changes_run_in_the_order_asked_and_a_dropped_one_passes_its_turn() {
        let marks = Arc::new(Marks::default());
        let (set, gone, clear) = (marks.ticket(), marks.ticket(), marks.ticket());
        assert!(ready(&set));
        assert!(!ready(&clear), "a clear waits for the set asked before it");
        drop(gone);
        assert!(!ready(&clear));
        drop(set);
        assert!(ready(&clear), "the dropped change passed its turn on");
        drop(clear);
        assert!(ready(&marks.ticket()));
    }
}
