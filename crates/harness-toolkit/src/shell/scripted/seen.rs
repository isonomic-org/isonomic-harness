// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the scripted backend was asked and what it holds, for tests to
//! read, and its clock.

use super::super::{Command, Confinement, LiveSink};
use super::steps::{Kind, Proc};
use super::{lock, ScriptedExec};
use harness_core::{CallId, Millis, SessionId};
use std::sync::Arc;

impl ScriptedExec {
    /// Every command that was run, in order, as the backend received it.
    pub fn ran(&self) -> Vec<Command> {
        lock(&self.state).ran.clone()
    }

    /// The confinement of the last command that was run.
    pub fn last_confinement(&self) -> Option<Confinement> {
        lock(&self.state).ran.last().map(|c| c.confinement.clone())
    }

    /// Every call a stop was requested for, each once, in order.
    pub fn cancels(&self) -> Vec<(SessionId, CallId)> {
        lock(&self.state).cancels.clone()
    }

    /// Every process stopped by id, in order.
    pub fn stops(&self) -> Vec<(SessionId, String)> {
        lock(&self.state).stops.clone()
    }

    /// How many commands are alive over all sessions: the running
    /// processes and the commands waiting in the foreground.
    pub fn alive(&self) -> usize {
        let st = lock(&self.state);
        let waiting = st.waiting.values().filter(|w| w.process.is_none());
        let procs = st.procs.values().flatten().filter(|p| p.running());
        procs.count() + waiting.count()
    }

    /// How many commands of one session are alive.
    pub fn alive_in(&self, session: &SessionId) -> usize {
        let st = lock(&self.state);
        let waiting = st
            .waiting
            .iter()
            .filter(|((s, _), w)| s == session && w.process.is_none());
        let procs = st.procs.get(session).into_iter().flatten();
        procs.filter(|p| p.running()).count() + waiting.count()
    }

    /// The deadline of the command `call` is waiting on passes: a
    /// [`super::Step::Late`] command becomes a process there and then. False when
    /// the call has no such command waiting.
    pub fn deadline(&self, session: &SessionId, call: &CallId) -> bool {
        let mut st = lock(&self.state);
        let key = (session.clone(), call.clone());
        let late = match st.waiting.get(&key) {
            Some(w) if !w.stopped && w.process.is_none() => w.late.clone(),
            _ => None,
        };
        let Some((folder, command)) = late else {
            return false;
        };
        let id = st.mint(session);
        let now = st.clock;
        let p = Proc::new(id.clone(), &folder, &command, Kind::Still, now);
        st.procs.entry(session.clone()).or_default().push(p);
        if let Some(w) = st.waiting.get_mut(&key) {
            w.process = Some(id);
            if let Some(waker) = w.waker.take() {
                waker.wake();
            }
        }
        true
    }

    /// The fake's clock now.
    pub fn now(&self) -> Millis {
        lock(&self.state).clock
    }

    /// Move the fake's clock: what is due happens, and waiting reads look
    /// again.
    pub fn advance(&self, ms: u64) {
        let mut st = lock(&self.state);
        st.clock += ms;
        st.settle();
        st.wake();
    }

    /// The `LiveSink` given by `watch`, to push output through in a test.
    pub fn sink(&self) -> Option<Arc<dyn LiveSink>> {
        lock(&self.state).sink.clone()
    }
}
