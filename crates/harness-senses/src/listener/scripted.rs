// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A listener that hears what a test tells it to.

use super::{EndReason, FileAsk, FileText, Heard, InputDevice, ListenSpec, Listener};
use super::{ListenerStatus, Permission, RoleInfo, Route, SpeechRole};
use crate::{SenseError, SenseResult};
use harness_core::capture::{GapReason, SystemPath};
use harness_core::future::{ready, BoxFuture, BoxStream, Stream};
use harness_core::senses::errors;
use harness_core::{CallId, CaptureId, SessionId};
use std::collections::{BTreeMap, VecDeque};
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
    roles: Vec<RoleInfo>,
    inputs: Vec<InputDevice>,
    status: Option<ListenerStatus>,
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    /// The calls made, by name, in order.
    calls: Vec<&'static str>,
    specs: Vec<ListenSpec>,
    refuse: Option<SenseError>,
    now: Option<(SessionId, CaptureId, Arc<Line>)>,
    /// What each file path gives.
    files: BTreeMap<String, SenseResult<FileText>>,
    /// File jobs that wait for ever, and the ones waiting now.
    hold: usize,
    waiting: Vec<(SessionId, CallId)>,
    asked: Vec<FileAsk>,
    file_wakers: Vec<Waker>,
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

fn not_open() -> SenseError {
    SenseError::new(errors::CAPTURE_UNKNOWN, "No such capture is listening.")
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
            roles: vec![RoleInfo::ready(SpeechRole::Accurate, false)],
            ..Self::default()
        }
    }

    /// What `status` answers; by default everything is allowed and the
    /// computer's sound is read by a tap.
    pub fn with_status(mut self, status: ListenerStatus) -> Self {
        self.status = Some(status);
        self
    }

    /// What `inputs` answers.
    pub fn with_inputs(mut self, inputs: Vec<InputDevice>) -> Self {
        self.inputs = inputs;
        self
    }

    /// A file job for `path` answers this.
    pub fn file(&self, path: &str, text: SenseResult<FileText>) {
        lock(&self.inner).files.insert(path.into(), text);
    }

    /// The next `n` file jobs wait until they are cancelled; a job beyond
    /// four waiting is `speech.busy`.
    pub fn file_waiting(&self, n: usize) {
        lock(&self.inner).hold = n;
    }

    /// Every file job asked, in order.
    pub fn files_asked(&self) -> Vec<FileAsk> {
        lock(&self.inner).asked.clone()
    }

    /// Said before the stop, transcribed after it.
    pub fn with_tail(mut self, tail: Vec<Heard>) -> Self {
        self.tail = tail;
        self
    }

    /// The roles this machine serves.
    pub fn with_roles(mut self, roles: Vec<RoleInfo>) -> Self {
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

    /// The trait's calls, by name (`start`, `stop`, `cancel`, `roles`,
    /// `pause`, `resume`, `transcribe_file`), in order.
    pub fn calls(&self) -> Vec<&'static str> {
        lock(&self.inner).calls.clone()
    }

    /// The specs of every start, in order.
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
        inner.calls.push("start");
        if inner.now.is_some() {
            let busy = SenseError::new(errors::CAPTURE_BUSY, "Another capture is listening.");
            return ready(Err(busy));
        }
        if let Some(e) = &inner.refuse {
            return ready(Err(e.clone()));
        }
        if !self.roles.iter().any(|r| r.role == spec.role) {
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
        lock(&self.inner).calls.push("stop");
        if let Some(line) = self.line(|s, c| s == session && c == capture) {
            line.push(self.tail.iter().cloned());
            line.push([Heard::Ended(EndReason::Stopped)]);
        }
        ready(())
    }

    fn cancel<'a>(&'a self, session: &'a SessionId, capture: &'a CaptureId) -> BoxFuture<'a, ()> {
        lock(&self.inner).calls.push("cancel");
        if let Some(line) = self.line(|s, c| s == session && c == capture) {
            line.cut(EndReason::Cancelled);
        }
        ready(())
    }

    fn roles(&self) -> Vec<RoleInfo> {
        lock(&self.inner).calls.push("roles");
        self.roles.clone()
    }

    fn inputs(&self) -> Vec<InputDevice> {
        self.inputs.clone()
    }

    fn status(&self) -> ListenerStatus {
        // Unless told otherwise, everything is allowed and the computer's
        // sound is read by a tap.
        self.status.clone().unwrap_or(ListenerStatus {
            microphone: Permission::Granted,
            system_audio: Some(SystemPath::Tap),
            system_permission: Permission::Granted,
            route: Route::Unknown,
            call_app: None,
        })
    }

    fn pause<'a>(
        &'a self,
        session: &'a SessionId,
        capture: &'a CaptureId,
    ) -> BoxFuture<'a, SenseResult<()>> {
        lock(&self.inner).calls.push("pause");
        let found = self.line(|s, c| s == session && c == capture).is_some();
        ready(found.then_some(()).ok_or_else(not_open))
    }

    fn resume<'a>(
        &'a self,
        session: &'a SessionId,
        capture: &'a CaptureId,
    ) -> BoxFuture<'a, SenseResult<()>> {
        lock(&self.inner).calls.push("resume");
        let Some(line) = self.line(|s, c| s == session && c == capture) else {
            return ready(Err(not_open()));
        };
        let source = crate::transcript::Source::Mic;
        let (at_ms, ms, reason) = (0, 0, GapReason::Paused);
        line.push([Heard::Gap {
            source,
            at_ms,
            ms,
            reason,
        }]);
        ready(Ok(()))
    }

    fn transcribe_file<'a>(&'a self, ask: &'a FileAsk) -> BoxFuture<'a, SenseResult<FileText>> {
        let me = self.inner.clone();
        Box::pin(async move {
            let id = (ask.session.clone(), ask.call.clone());
            {
                let mut inner = lock(&me);
                inner.calls.push("transcribe_file");
                inner.asked.push(ask.clone());
                if inner.waiting.len() >= 4 {
                    let why =
                        "Four transcriptions are already waiting. Try again when one is done.";
                    return Err(SenseError::new(errors::SPEECH_BUSY, why));
                }
                if inner.hold == 0 {
                    return inner.files.get(&ask.path).cloned().unwrap_or_else(|| {
                        Err(SenseError::new(
                            errors::AUDIO_FORMAT,
                            "This is not sound that can be read.",
                        ))
                    });
                }
                inner.hold -= 1;
                inner.waiting.push(id.clone());
            }
            std::future::poll_fn(|cx| {
                let mut inner = lock(&me);
                match inner.waiting.contains(&id) {
                    true => {
                        inner.file_wakers.push(cx.waker().clone());
                        Poll::Pending
                    }
                    false => Poll::Ready(()),
                }
            })
            .await;
            Err(SenseError::new(
                errors::SPEECH_FAILED,
                "The transcription was cancelled.",
            ))
        })
    }

    fn cancel_file<'a>(&'a self, session: &'a SessionId, call: &'a CallId) -> BoxFuture<'a, ()> {
        let mut inner = lock(&self.inner);
        inner.waiting.retain(|(s, c)| s != session || c != call);
        let wakers = std::mem::take(&mut inner.file_wakers);
        drop(inner);
        wakers.into_iter().for_each(Waker::wake);
        ready(())
    }

    fn busy(&self) -> Option<(SessionId, CaptureId)> {
        let inner = lock(&self.inner);
        inner.now.as_ref().map(|(s, c, _)| (s.clone(), c.clone()))
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        let mut inner = lock(&self.inner);
        inner.waiting.retain(|(s, _)| !sessions.contains(s));
        let wakers = std::mem::take(&mut inner.file_wakers);
        drop(inner);
        wakers.into_iter().for_each(Waker::wake);
        if let Some(line) = self.line(|s, _| sessions.contains(s)) {
            line.cut(EndReason::Cancelled);
        }
        ready(())
    }
}
