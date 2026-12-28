// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The file jobs a cancelled call must end: the kit marks the call, and
//! the call's own future asks the listener to cancel its job.

use crate::feed::lock;
use harness_core::{CallId, SessionId};
use std::sync::Mutex;
use std::task::Waker;

/// The calls that run a file job now.
#[derive(Default)]
pub(super) struct Stops(Mutex<Vec<Job>>);

struct Job {
    session: SessionId,
    call: CallId,
    stopped: bool,
    waker: Option<Waker>,
}

impl Stops {
    /// The call runs a job.
    pub(super) fn begin(&self, session: &SessionId, call: &CallId) {
        lock(&self.0).push(Job {
            session: session.clone(),
            call: call.clone(),
            stopped: false,
            waker: None,
        });
    }

    /// Whether the call was cancelled; if not, wake `waker` when it is.
    pub(super) fn stopped(&self, session: &SessionId, call: &CallId, waker: &Waker) -> bool {
        let mut jobs = lock(&self.0);
        let Some(job) = jobs
            .iter_mut()
            .find(|j| j.session == *session && j.call == *call)
        else {
            return false;
        };
        job.waker = Some(waker.clone());
        job.stopped
    }

    /// The call was cancelled.
    pub(super) fn stop(&self, session: &SessionId, call: &CallId) {
        let mut jobs = lock(&self.0);
        let job = jobs
            .iter_mut()
            .find(|j| j.session == *session && j.call == *call);
        if let Some(job) = job {
            job.stopped = true;
            if let Some(w) = job.waker.take() {
                w.wake();
            }
        }
    }

    /// The call's job is over.
    pub(super) fn end(&self, session: &SessionId, call: &CallId) {
        lock(&self.0).retain(|j| j.session != *session || j.call != *call);
    }
}
