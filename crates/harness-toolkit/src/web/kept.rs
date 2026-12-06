// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a call resolved, kept from its access check to its run.

use harness_core::{CallId, SessionId};
use std::collections::VecDeque;
use std::sync::Mutex;

/// Resolved calls kept at most for one session; its oldest is dropped
/// first, so one session never drops another's.
const PER_SESSION: usize = 64;
/// Resolved calls kept at most over all sessions.
const IN_ALL: usize = 4096;

type Key = (SessionId, CallId);

/// What each resolved call will touch, by session and call, until it
/// runs. Bounded: a call that never runs is dropped in the end.
pub(crate) struct Kept<T> {
    items: Mutex<VecDeque<(Key, T)>>,
}

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self {
            items: Mutex::new(VecDeque::new()),
        }
    }
}

impl<T> Kept<T> {
    fn lock(&self) -> std::sync::MutexGuard<'_, VecDeque<(Key, T)>> {
        self.items.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Keep `value` for the call, replacing what was kept for it.
    pub(crate) fn put(&self, session: &SessionId, call: &CallId, value: T) {
        let key = (session.clone(), call.clone());
        let mut kept = self.lock();
        kept.retain(|(k, _)| *k != key);
        if kept.iter().filter(|(k, _)| k.0 == key.0).count() >= PER_SESSION {
            if let Some(i) = kept.iter().position(|(k, _)| k.0 == key.0) {
                kept.remove(i);
            }
        }
        if kept.len() >= IN_ALL {
            kept.pop_front();
        }
        kept.push_back((key, value));
    }

    /// Take what was kept for the call.
    pub(crate) fn take(&self, session: &SessionId, call: &CallId) -> Option<T> {
        let mut kept = self.lock();
        let i = kept
            .iter()
            .position(|(k, _)| &k.0 == session && &k.1 == call)?;
        kept.remove(i).map(|(_, v)| v)
    }

    /// Drop what was kept for these sessions.
    pub(crate) fn forget(&self, sessions: &[SessionId]) {
        self.lock().retain(|(k, _)| !sessions.contains(&k.0));
    }
}
