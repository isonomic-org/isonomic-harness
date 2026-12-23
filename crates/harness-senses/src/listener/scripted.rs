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
/// [`hear`](Self::hear) adds; on `stop` it hears the tail. A capture holds
/// the listener until its `Ended` is read or its stream is dropped.
#[derive(Default)]
pub struct ScriptedListener {
    script: Vec<Heard>,
    tail: Vec<Heard>,
    roles: Vec<(SpeechRole, bool)>,
    inner: Arc<Mutex<Inner>>,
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
    /// Its `Ended` was read.
    over: bool,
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
        let waker = q.waker.take();
        drop(q);
        if let Some(w) = waker {
            w.wake();
        }
    }

    /// Nothing more, and nothing that is still waiting, but this.
    fn cut(&self, end: EndReason) {
        let mut q = lock(&self.0);
        if q.over {
            return;
        }
        q.items.clear();
        q.items.push_back(Heard::Ended(end));
        q.ended = true;
        let waker = q.waker.take();
        drop(q);
        if let Some(w) = waker {
            w.wake();
        }
    }
}

struct Stretch {
    line: Arc<Line>,
    listener: Arc<Mutex<Inner>>,
}

impl Stretch {
    /// The listener is free for the next capture.
    fn free(&self) {
        let mut inner = lock(&self.listener);
        inner.now.take_if(|(_, _, l)| Arc::ptr_eq(l, &self.line));
    }
}

impl Drop for Stretch {
    fn drop(&mut self) {
        self.free();
    }
}

impl Stream for Stretch {
    type Item = Heard;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Heard>> {
        let mut q = lock(&self.line.0);
        match q.items.pop_front() {
            Some(item) => {
                q.over = matches!(item, Heard::Ended(_));
                let over = q.over;
                drop(q);
                if over {
                    self.free();
                }
                Poll::Ready(Some(item))
            }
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
        if let Some(line) = self.line(|_, _| true) {
            line.push([heard]);
        }
    }

    /// Every spec a capture started with, in order.
    pub fn specs(&self) -> Vec<ListenSpec> {
        lock(&self.inner).specs.clone()
    }

    fn line(&self, which: impl Fn(&SessionId, &CaptureId) -> bool) -> Option<Arc<Line>> {
        let inner = lock(&self.inner);
        let now = inner.now.as_ref().filter(|(s, c, _)| which(s, c));
        now.map(|(_, _, line)| line.clone())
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
        if !self.roles.iter().any(|(role, _)| *role == spec.role) {
            let none = SenseError::new(errors::SPEECH_NO_MODEL, "No such speech model.");
            return ready(Err(none));
        }
        let line = Arc::new(Line::default());
        line.push(self.script.iter().cloned());
        inner.now = Some((spec.session.clone(), spec.capture.clone(), line.clone()));
        inner.specs.push(spec);
        let stream: BoxStream<'static, Heard> = Box::pin(Stretch {
            line,
            listener: self.inner.clone(),
        });
        ready(Ok(stream))
    }

    fn stop<'a>(&'a self, session: &'a SessionId, capture: &'a CaptureId) -> BoxFuture<'a, ()> {
        if let Some(line) = self.line(|s, c| s == session && c == capture) {
            line.push(self.tail.iter().cloned());
            line.push([Heard::Ended(EndReason::Stopped)]);
        }
        ready(())
    }

    fn cancel<'a>(&'a self, session: &'a SessionId, capture: &'a CaptureId) -> BoxFuture<'a, ()> {
        if let Some(line) = self.line(|s, c| s == session && c == capture) {
            line.cut(EndReason::Cancelled);
        }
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
        if let Some(line) = self.line(|s, _| sessions.contains(s)) {
            line.cut(EndReason::Cancelled);
        }
        ready(())
    }
}
