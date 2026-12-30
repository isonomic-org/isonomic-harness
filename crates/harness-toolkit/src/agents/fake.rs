// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `FakeHelpers`: a scripted [`Helpers`] with no session behind it.

use super::{HelperEnd, HelperRefusal, HelperRequest, HelperStop, Helpers};
use harness_core::future::{ready, BoxFuture};
use harness_core::{SessionId, Usage};
use std::collections::VecDeque;
use std::sync::Mutex;

type Answer = Result<HelperEnd, HelperRefusal>;

/// Answers each `run` with the next scripted answer, or, with none left, a
/// helper that finished with reply `ok`. Reads no clock.
#[derive(Debug, Default)]
pub struct FakeHelpers {
    queue: Mutex<VecDeque<Answer>>,
    requests: Mutex<Vec<HelperRequest>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl FakeHelpers {
    /// The answer of the next `run`.
    pub fn then(&self, answer: Answer) -> &Self {
        lock(&self.queue).push_back(answer);
        self
    }

    /// Every request received, in order.
    pub fn requests(&self) -> Vec<HelperRequest> {
        lock(&self.requests).clone()
    }
}

impl Helpers for FakeHelpers {
    fn run<'a>(&'a self, request: HelperRequest) -> BoxFuture<'a, Answer> {
        let n = {
            let mut seen = lock(&self.requests);
            seen.push(request);
            seen.len()
        };
        let next = lock(&self.queue).pop_front();
        ready(next.unwrap_or_else(|| {
            Ok(HelperEnd {
                child: SessionId::new(format!("sub_{n:04}")),
                stop: HelperStop::Done,
                reply: Some("ok".into()),
                steps: 1,
                usage: Usage::default(),
                needed_person: 0,
                cap: 16_384,
            })
        }))
    }
}
