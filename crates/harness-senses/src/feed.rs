// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What one scripted stream still has to give: items pushed by a fake,
//! read by the stream, closed by its last item. The scripted listener and
//! the scripted speaker share it.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

/// An item whose kind may be the stream's last.
pub(crate) trait Last {
    /// This item ends the stream.
    fn last(&self) -> bool;
}

/// The queue of one stream.
pub(crate) struct Feed<T>(Mutex<Queue<T>>);

struct Queue<T> {
    items: VecDeque<T>,
    ended: bool,
    /// Its last item was read.
    over: bool,
    waker: Option<Waker>,
}

impl<T> Default for Feed<T> {
    fn default() -> Self {
        Feed(Mutex::new(Queue {
            items: VecDeque::new(),
            ended: false,
            over: false,
            waker: None,
        }))
    }
}

/// A lock that a panic elsewhere does not poison.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl<T: Last> Feed<T> {
    fn wake(mut q: MutexGuard<'_, Queue<T>>) {
        let waker = q.waker.take();
        drop(q);
        if let Some(w) = waker {
            w.wake();
        }
    }

    /// Add items; nothing after a last one.
    pub(crate) fn push(&self, items: impl IntoIterator<Item = T>) {
        let mut q = lock(&self.0);
        for item in items {
            if q.ended {
                break;
            }
            q.ended = item.last();
            q.items.push_back(item);
        }
        Self::wake(q);
    }

    /// Nothing more, and nothing that is still waiting, but `end`. No
    /// effect once the last item was read.
    pub(crate) fn cut(&self, end: T) {
        let mut q = lock(&self.0);
        if q.over {
            return;
        }
        q.items.clear();
        q.items.push_back(end);
        q.ended = true;
        Self::wake(q);
    }

    /// Whether its last item is queued or read.
    pub(crate) fn ended(&self) -> bool {
        lock(&self.0).ended
    }

    /// The next item, and whether it was the last.
    pub(crate) fn poll(&self, cx: &mut Context<'_>) -> Poll<Option<(T, bool)>> {
        let mut q = lock(&self.0);
        match q.items.pop_front() {
            Some(item) => {
                q.over = item.last();
                let over = q.over;
                Poll::Ready(Some((item, over)))
            }
            None if q.ended => Poll::Ready(None),
            None => {
                q.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}
