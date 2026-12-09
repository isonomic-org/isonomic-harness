// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Cancel tokens: a flag a request is stopped with, and a future that ends
//! when it is set, so work can stop while it waits.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// Cancels a request when set.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    set: AtomicBool,
    /// The tasks waiting on [`CancelToken::cancelled`], one waker each.
    waiting: Mutex<BTreeMap<u64, Waker>>,
    next: AtomicU64,
}

impl CancelToken {
    /// Whether `other` is this token, not just one in the same state.
    pub(crate) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// A fresh token.
    pub fn new() -> Self {
        Self::default()
    }

    /// Cancel, and wake every task waiting on [`cancelled`](Self::cancelled).
    pub fn cancel(&self) {
        self.0.set.store(true, SeqCst);
        let waiting = std::mem::take(&mut *self.waiting());
        for (_, w) in waiting {
            w.wake();
        }
    }

    /// Whether it was cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.0.set.load(SeqCst)
    }

    /// A future that ends once the token is cancelled.
    pub fn cancelled(&self) -> Cancelled {
        Cancelled {
            token: self.clone(),
            id: self.0.next.fetch_add(1, SeqCst),
        }
    }

    fn waiting(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, Waker>> {
        self.0.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The future returned by [`CancelToken::cancelled`].
#[derive(Debug)]
pub struct Cancelled {
    token: CancelToken,
    id: u64,
}

impl Future for Cancelled {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.token.is_cancelled() {
            return Poll::Ready(());
        }
        self.token.waiting().insert(self.id, cx.waker().clone());
        // A cancel between the check and the insert took the wakers first.
        match self.token.is_cancelled() {
            true => Poll::Ready(()),
            false => Poll::Pending,
        }
    }
}

impl Drop for Cancelled {
    fn drop(&mut self) {
        self.token.waiting().remove(&self.id);
    }
}

/// `fut`, unless `token` is cancelled first: then `None`. A cancel is
/// seen first when both are ready.
pub(crate) async fn unless_cancelled<F: Future>(token: &CancelToken, fut: F) -> Option<F::Output> {
    let mut fut = std::pin::pin!(fut);
    let mut cancelled = std::pin::pin!(token.cancelled());
    std::future::poll_fn(move |cx| {
        if cancelled.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        fut.as_mut().poll(cx).map(Some)
    })
    .await
}
