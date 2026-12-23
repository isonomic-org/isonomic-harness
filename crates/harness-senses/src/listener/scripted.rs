// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A listener that hears what a test tells it to.

use super::{EndReason, Heard, ListenSpec, Listener, SpeechRole};
use crate::{SenseError, SenseResult};
use harness_core::future::{ready, BoxFuture, BoxStream, Stream};
use harness_core::senses::errors;
use harness_core::{CaptureId, SessionId};
use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

/// A listener for tests: each capture hears the script at once, then what
/// [`hear`](Self::hear) adds; on `stop` it hears the tail.
#[derive(Default)]
pub struct ScriptedListener {
    script: Vec<Heard>,
    tail: Vec<Heard>,
    roles: Vec<(SpeechRole, bool)>,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    specs: Vec<ListenSpec>,
    refuse: Option<SenseError>,
    now: Option<(SessionId, CaptureId, Arc<Line>)>,
}

/// What one capture's stream still has to give.
#[derive(Default)]
struct Line(Mutex<Queue>);

#[derive(Default)]
struct Queue {
    items: VecDeque<Heard>,
    ended: bool,
    waker: Option<Waker>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Line {
    fn push(&self, items: impl IntoIterator<Item = Heard>) {
        let mut q = lock(&self.0);
        for item in items {
            if q.ended {
                break;
            }
            q.ended = matches!(item, Heard::Ended(_));
            q.items.push_back(item);
        }
        if let Some(w) = q.waker.take() {
            w.wake();
        }
    }
}

struct Stretch(Arc<Line>);

impl Stream for Stretch {
    type Item = Heard;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Heard>> {
        let mut q = lock(&self.0 .0);
        match q.items.pop_front() {
            Some(item) => Poll::Ready(Some(item)),
            None if q.ended => Poll::Ready(None),
            None => {
                q.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

impl ScriptedListener {
    /// Each capture hears `script` as soon as it starts.
    pub fn new(script: Vec<Heard>) -> Self {
        ScriptedListener {
            script,
            roles: vec![(SpeechRole::Accurate, false)],
            ..Self::default()
        }
    }

    /// Said before the stop, transcribed after it.
    pub fn with_tail(mut self, tail: Vec<Heard>) -> Self {
        self.tail = tail;
        self
    }

    /// The roles this machine serves.
    pub fn with_roles(mut self, roles: Vec<(SpeechRole, bool)>) -> Self {
        self.roles = roles;
        self
    }

    /// The next starts fail with `error`, or work again with `None`.
    pub fn refuse(&self, error: Option<SenseError>) {
        lock(&self.inner).refuse = error;
    }

    /// The capture that listens now hears this too.
    pub fn hear(&self, heard: Heard) {
        let mut inner = lock(&self.inner);
        let ends = matches!(heard, Heard::Ended(_));
        if let Some((_, _, line)) = &inner.now {
            line.push([heard]);
        }
        if ends {
            inner.now = None;
        }
    }

    /// Every spec a capture started with, in order.
    pub fn specs(&self) -> Vec<ListenSpec> {
        lock(&self.inner).specs.clone()
    }

    fn end(&self, which: impl Fn(&SessionId, &CaptureId) -> bool, drain: bool) {
        let mut inner = lock(&self.inner);
        let Some((_, _, line)) = inner.now.take_if(|(s, c, _)| which(s, c)) else {
            return;
        };
        if drain {
            line.push(self.tail.iter().cloned());
            line.push([Heard::Ended(EndReason::Stopped)]);
        } else {
            lock(&line.0).items.clear();
            line.push([Heard::Ended(EndReason::Cancelled)]);
        }
    }
}

impl Listener for ScriptedListener {
    fn start(&self, spec: ListenSpec) -> BoxFuture<'_, SenseResult<BoxStream<'static, Heard>>> {
        let mut inner = lock(&self.inner);
        if inner.now.is_some() {
            let busy = SenseError::new(errors::CAPTURE_BUSY, "Another capture is listening.");
            return ready(Err(busy));
        }
        if let Some(e) = &inner.refuse {
            return ready(Err(e.clone()));
        }
        let line = Arc::new(Line::default());
        line.push(self.script.iter().cloned());
        if !lock(&line.0).ended {
            inner.now = Some((spec.session.clone(), spec.capture.clone(), line.clone()));
        }
        inner.specs.push(spec);
        let stream: BoxStream<'static, Heard> = Box::pin(Stretch(line));
        ready(Ok(stream))
    }

    fn stop<'a>(&'a self, session: &'a SessionId, capture: &'a CaptureId) -> BoxFuture<'a, ()> {
        self.end(|s, c| s == session && c == capture, true);
        ready(())
    }

    fn cancel<'a>(&'a self, session: &'a SessionId, capture: &'a CaptureId) -> BoxFuture<'a, ()> {
        self.end(|s, c| s == session && c == capture, false);
        ready(())
    }

    fn roles(&self) -> Vec<(SpeechRole, bool)> {
        self.roles.clone()
    }

    fn busy(&self) -> Option<(SessionId, CaptureId)> {
        let inner = lock(&self.inner);
        inner.now.as_ref().map(|(s, c, _)| (s.clone(), c.clone()))
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        self.end(|s, _| sessions.contains(s), false);
        ready(())
    }
}
