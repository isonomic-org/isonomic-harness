// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A listener that hears what a test tells it to, on a clock of its own
//! that only [`ScriptedListener::pass`] moves.

mod files;
mod line;

use super::SpeechRole;
use super::{EndReason, Heard, InputDevice, ListenSpec, Listener};
use super::{FileAsk, FileText, ListenerStatus, Permission, RoleInfo, RoleState, Route};
use crate::feed::lock;
use crate::transcript::{HeardSegment, Source};
use crate::{SenseError, SenseResult};
use harness_core::capture::{GapReason, SystemPath};
use harness_core::future::{ready, BoxFuture, BoxStream};
use harness_core::senses::errors;
use harness_core::{CallId, CaptureId, SessionId};
use line::{Line, Stretch};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

/// A listener for tests. Each capture hears `Ready` for each of its
/// sources, then the script, then what [`hear`](Self::hear) adds. On
/// `stop` it hears the tail, then the queued finals, each once its work
/// time has passed, then `Ended(Stopped)`. A capture holds the listener
/// until its `Ended` is read or its stream is dropped.
#[derive(Default)]
pub struct ScriptedListener {
    script: Vec<Heard>,
    tail: Vec<Heard>,
    queued: Vec<(HeardSegment, u64)>,
    roles: Vec<RoleInfo>,
    inputs: Vec<InputDevice>,
    status: Option<ListenerStatus>,
    ready_after: Option<u64>,
    swallow_stop: bool,
    marker: Option<String>,
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    /// The calls made, by name, in order.
    calls: Vec<&'static str>,
    specs: Vec<ListenSpec>,
    refuse: Option<SenseError>,
    now: Option<(SessionId, CaptureId, Arc<Line>)>,
    /// The tail and the queued finals of the capture now were given.
    decoded: bool,
    /// The listener's clock, and its time when the capture started and
    /// when it was paused.
    clock: u64,
    started: u64,
    paused: Option<u64>,
    /// What waits for the clock, or for the capture to end.
    wakers: Vec<Waker>,
    /// What each file path gives.
    files: BTreeMap<String, SenseResult<FileText>>,
    /// File jobs that wait for ever, and the ones waiting now.
    hold: usize,
    waiting: Vec<(SessionId, CallId)>,
    asked: Vec<FileAsk>,
    /// The next capture hears only zero samples for this long, and the
    /// one listening now does.
    zeros: Option<u64>,
    zeros_now: Option<u64>,
    /// The person goes on speaking this long after each stop or cancel.
    after_stop: Option<u64>,
}

fn not_open() -> SenseError {
    SenseError::new(errors::CAPTURE_UNKNOWN, "No such capture is listening.")
}

fn wake(wakers: Vec<Waker>) {
    wakers.into_iter().for_each(Waker::wake);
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

    /// A final already heard and not yet decoded: after a stop it comes
    /// `work_ms` after the one before (the first, after the stop), with
    /// that work time.
    pub fn queued(mut self, segment: HeardSegment, work_ms: u64) -> Self {
        self.queued.push((segment, work_ms));
        self
    }

    /// The roles are on disk and not loaded: `Standby`. A start resolves
    /// `ms` later on the clock; nothing is heard before.
    pub fn ready_after(mut self, ms: u64) -> Self {
        self.ready_after = Some(ms);
        self
    }

    /// `stop` is recorded and nothing ends.
    pub fn swallow_stop(mut self) -> Self {
        self.swallow_stop = true;
        self
    }

    /// A private string the listener holds, as an engine holds sound: no
    /// output may contain it.
    pub fn marker(mut self, text: &str) -> Self {
        self.marker = Some(text.into());
        self
    }

    /// The private string of [`marker`](Self::marker).
    pub fn planted(&self) -> Option<&str> {
        self.marker.as_deref()
    }

    /// The next starts fail with `error`, or work again with `None`.
    pub fn refuse(&self, error: Option<SenseError>) {
        lock(&self.inner).refuse = error;
    }

    /// The next capture's microphone gives only zero samples, for `ms`:
    /// it hears nothing, and its stop reports the loss for the whole
    /// capture.
    pub fn zeros(&self, ms: u64) {
        lock(&self.inner).zeros = Some(ms);
    }

    /// The person goes on speaking for `ms` after each stop or cancel: a
    /// stop hears it as one final, `after`, cut at the spec's longest
    /// tail; a cancel hears none of it.
    pub fn speech_after_stop(&self, ms: u64) {
        lock(&self.inner).after_stop = Some(ms);
    }

    /// The capture that listens now hears this too.
    pub fn hear(&self, heard: Heard) {
        if let Some(line) = self.line(|_, _| true) {
            line.feed.push([heard]);
        }
    }

    /// What the capture now owes is given at once, as though decoded early:
    /// the tail, then the queued finals. A stop then owes nothing more.
    pub fn decode_now(&self) {
        let Some(line) = self.line(|_, _| true) else {
            return;
        };
        let mut inner = lock(&self.inner);
        if std::mem::replace(&mut inner.decoded, true) {
            return;
        }
        drop(inner);
        line.feed.push(self.tail.iter().cloned());
        let queued = self.queued.iter().map(|(segment, work)| {
            Heard::Final(HeardSegment {
                work_ms: u32::try_from(*work).unwrap_or(u32::MAX),
                ..segment.clone()
            })
        });
        line.feed.push(queued);
    }

    /// Let `ms` pass on the listener's clock.
    pub fn pass(&self, ms: u64) {
        let mut inner = lock(&self.inner);
        inner.clock += ms;
        let wakers = std::mem::take(&mut inner.wakers);
        drop(inner);
        wake(wakers);
    }

    /// Time on the clock since the capture that listens now started.
    pub fn elapsed(&self) -> u64 {
        let inner = lock(&self.inner);
        inner.clock - inner.started
    }

    /// The trait's calls, by name (`start`, `stop`, `cancel`, `roles`,
    /// `pause`, `resume`, `transcribe_file`, `cancel_file`, `forget`), in
    /// order.
    pub fn calls(&self) -> Vec<&'static str> {
        lock(&self.inner).calls.clone()
    }

    /// The specs of every start, in order.
    pub fn specs(&self) -> Vec<ListenSpec> {
        lock(&self.inner).specs.clone()
    }

    /// Where the script's speech ends: the after-stop speech comes later.
    fn heard_until(&self) -> u64 {
        let finals = self
            .script
            .iter()
            .chain(&self.tail)
            .filter_map(|h| match h {
                Heard::Final(s) => Some(s.end_ms),
                _ => None,
            });
        let queued = self.queued.iter().map(|(s, _)| s.end_ms);
        finals.chain(queued).max().unwrap_or(0)
    }

    fn line(&self, which: impl Fn(&SessionId, &CaptureId) -> bool) -> Option<Arc<Line>> {
        let inner = lock(&self.inner);
        let now = inner.now.as_ref().filter(|(s, c, _)| which(s, c));
        now.map(|(_, _, line)| line.clone())
    }

    /// Open the capture now, or say why not.
    fn open(&self, spec: ListenSpec) -> SenseResult<BoxStream<'static, Heard>> {
        let mut inner = lock(&self.inner);
        if inner.now.is_some() {
            let busy = SenseError::new(errors::CAPTURE_BUSY, "Another capture is listening.");
            return Err(busy);
        }
        if let Some(e) = &inner.refuse {
            return Err(e.clone());
        }
        if !self.roles.iter().any(|r| r.role == spec.role) {
            let none = SenseError::new(errors::SPEECH_NO_MODEL, "No such speech model.");
            return Err(none);
        }
        let line = Arc::new(Line::default());
        let ready = spec.sources.iter().map(|source| Heard::Ready {
            source: *source,
            at_ms: 0,
        });
        inner.zeros_now = inner.zeros.take();
        let script = match inner.zeros_now {
            Some(_) => Vec::new(),
            None => self.script.clone(),
        };
        line.feed.push(ready.chain(script));
        inner.now = Some((spec.session.clone(), spec.capture.clone(), line.clone()));
        (inner.started, inner.paused, inner.decoded) = (inner.clock, None, false);
        inner.specs.push(spec);
        Ok(Box::pin(Stretch {
            line,
            listener: self.inner.clone(),
        }))
    }
}

impl Listener for ScriptedListener {
    fn start(&self, spec: ListenSpec) -> BoxFuture<'_, SenseResult<BoxStream<'static, Heard>>> {
        let asked = {
            let mut inner = lock(&self.inner);
            inner.calls.push("start");
            inner.clock
        };
        let Some(after) = self.ready_after else {
            return ready(self.open(spec));
        };
        let mut spec = Some(spec);
        Box::pin(std::future::poll_fn(move |cx| {
            let mut inner = lock(&self.inner);
            if inner.clock < asked + after {
                inner.wakers.push(cx.waker().clone());
                return Poll::Pending;
            }
            drop(inner);
            Poll::Ready(self.open(spec.take().expect("polled once ready")))
        }))
    }

    fn stop<'a>(&'a self, session: &'a SessionId, capture: &'a CaptureId) -> BoxFuture<'a, ()> {
        let (clock, decoded, zeros, after) = {
            let mut inner = lock(&self.inner);
            inner.calls.push("stop");
            let tail = inner.specs.last().map_or(0, |s| u64::from(s.tail_ms.1));
            let after = inner
                .after_stop
                .map(|ms| (inner.clock - inner.started, ms.min(tail)));
            let zeros = inner
                .zeros_now
                .take()
                .map(|z| z.min(inner.clock - inner.started));
            (inner.clock, inner.decoded, zeros, after)
        };
        let line = self.line(|s, c| s == session && c == capture);
        if let Some(line) = line.filter(|l| !self.swallow_stop && !l.stopping()) {
            if let Some(ms) = zeros {
                let source = Source::Mic;
                line.feed.push([Heard::Lost {
                    source,
                    at_ms: 0,
                    ms,
                }]);
                line.drain(Vec::new(), clock);
                return ready(());
            }
            let mut queued = self.queued.clone();
            if let Some((now, ms)) = after {
                let start_ms = now.max(self.heard_until());
                let segment = HeardSegment {
                    source: Source::Mic,
                    start_ms,
                    end_ms: start_ms + ms,
                    text: "after".into(),
                    ..HeardSegment::default()
                };
                queued.push((segment, 0));
            }
            match decoded {
                true => line.drain(queued.split_off(self.queued.len()), clock),
                false => {
                    line.feed.push(self.tail.iter().cloned());
                    line.drain(queued, clock);
                }
            }
        }
        ready(())
    }

    fn cancel<'a>(&'a self, session: &'a SessionId, capture: &'a CaptureId) -> BoxFuture<'a, ()> {
        lock(&self.inner).calls.push("cancel");
        if let Some(line) = self.line(|s, c| s == session && c == capture) {
            line.cut(Heard::Ended(EndReason::Cancelled));
        }
        ready(())
    }

    fn roles(&self) -> Vec<RoleInfo> {
        lock(&self.inner).calls.push("roles");
        let standby = |r: &RoleInfo| RoleInfo {
            state: RoleState::Standby,
            ..r.clone()
        };
        match self.ready_after {
            Some(_) => self.roles.iter().map(standby).collect(),
            None => self.roles.clone(),
        }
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
        let found = self.line(|s, c| s == session && c == capture).is_some();
        let mut inner = lock(&self.inner);
        inner.calls.push("pause");
        if found && inner.paused.is_none() {
            inner.paused = Some(inner.clock - inner.started);
        }
        ready(found.then_some(()).ok_or_else(not_open))
    }

    /// Writes a `Gap {paused}` for each source, of the time since `pause`.
    fn resume<'a>(
        &'a self,
        session: &'a SessionId,
        capture: &'a CaptureId,
    ) -> BoxFuture<'a, SenseResult<()>> {
        let line = self.line(|s, c| s == session && c == capture);
        let mut inner = lock(&self.inner);
        inner.calls.push("resume");
        let Some(line) = line else {
            return ready(Err(not_open()));
        };
        let at_ms = inner.paused.take().unwrap_or(inner.clock - inner.started);
        let ms = (inner.clock - inner.started).saturating_sub(at_ms);
        let sources = inner.specs.last().map(|s| s.sources.clone());
        drop(inner);
        line.feed.push(
            sources
                .unwrap_or_default()
                .into_iter()
                .map(|source| Heard::Gap {
                    source,
                    at_ms,
                    ms,
                    reason: GapReason::Paused,
                }),
        );
        ready(Ok(()))
    }

    fn transcribe_file<'a>(&'a self, ask: &'a FileAsk) -> BoxFuture<'a, SenseResult<FileText>> {
        files::transcribe(self.inner.clone(), ask)
    }

    fn cancel_file<'a>(&'a self, session: &'a SessionId, call: &'a CallId) -> BoxFuture<'a, ()> {
        files::drop_jobs(&self.inner, |(s, c)| s == session && c == call);
        ready(())
    }

    fn busy(&self) -> Option<(SessionId, CaptureId)> {
        let inner = lock(&self.inner);
        inner.now.as_ref().map(|(s, c, _)| (s.clone(), c.clone()))
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        lock(&self.inner).calls.push("forget");
        files::drop_jobs(&self.inner, |(s, _)| sessions.contains(s));
        if let Some(line) = self.line(|s, _| sessions.contains(s)) {
            line.cut(Heard::Ended(EndReason::Cancelled));
        }
        ready(())
    }
}
