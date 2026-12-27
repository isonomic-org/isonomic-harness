// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`MemoryResults`]: the in-memory result store, with the same limits as
//! a real one (settable for tests).

use super::{head, KeptError, ResultStore, RESULT_MAX, SESSION_MAX};
use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

/// The fake store: in memory, keyed by session first.
#[derive(Debug)]
pub struct MemoryResults {
    result_max: usize,
    session_max: usize,
    inner: Mutex<Kept>,
}

#[derive(Debug, Default)]
struct Kept {
    /// Per session, its results in the order they were kept.
    texts: BTreeMap<SessionId, Vec<(CallId, String)>>,
    /// Per session, the calls dropped for its size limit.
    gone: BTreeMap<SessionId, Vec<CallId>>,
    /// Child to parent, with the calls the child may read there.
    links: BTreeMap<SessionId, (SessionId, BTreeSet<CallId>)>,
    reads: Vec<(SessionId, CallId)>,
}

impl Default for MemoryResults {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryResults {
    /// A store with the real limits.
    pub fn new() -> Self {
        Self::with_limits(RESULT_MAX, SESSION_MAX)
    }

    /// A store with other limits.
    pub fn with_limits(result_max: usize, session_max: usize) -> Self {
        Self {
            result_max,
            session_max,
            inner: Mutex::default(),
        }
    }

    /// Reads served, as (session, call): the session whose text was read.
    pub fn reads(&self) -> Vec<(SessionId, CallId)> {
        self.lock().reads.clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl ResultStore for MemoryResults {
    fn put<'a>(
        &'a self,
        session: &'a SessionId,
        call: &'a CallId,
        text: &'a str,
    ) -> BoxFuture<'a, Result<usize, KeptError>> {
        let kept = head(text, self.result_max).to_owned();
        let size = kept.len();
        let mut k = self.lock();
        let Kept { texts, gone, .. } = &mut *k;
        let list = texts.entry(session.clone()).or_default();
        list.retain(|(c, _)| c != call);
        let mut held: usize = list.iter().map(|(_, t)| t.len()).sum();
        while held + size > self.session_max && !list.is_empty() {
            let (old, t) = list.remove(0);
            held -= t.len();
            gone.entry(session.clone()).or_default().push(old);
        }
        list.push((call.clone(), kept));
        ready(Ok(size))
    }

    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        call: &'a CallId,
    ) -> BoxFuture<'a, Result<String, KeptError>> {
        let mut k = self.lock();
        // Through a link only a call from before the fork, which the
        // session's own link names: its history holds its ancestors' too.
        let forked_before = k
            .links
            .get(session)
            .is_some_and(|(_, calls)| calls.contains(call));
        let mut at = Some(session.clone());
        let mut seen = 0;
        while let Some(s) = at {
            if let Some((_, t)) = k
                .texts
                .get(&s)
                .and_then(|l| l.iter().find(|(c, _)| c == call))
            {
                let t = t.clone();
                k.reads.push((s, call.clone()));
                return ready(Ok(t));
            }
            if k.gone.get(&s).is_some_and(|g| g.contains(call)) {
                return ready(Err(KeptError::Gone));
            }
            if !forked_before {
                break;
            }
            seen += 1;
            at = k
                .links
                .get(&s)
                .map(|(p, _)| p.clone())
                .filter(|_| seen < 64);
        }
        ready(Err(KeptError::Unknown))
    }

    fn link<'a>(
        &'a self,
        parent: &'a SessionId,
        child: &'a SessionId,
        calls: &'a [CallId],
    ) -> BoxFuture<'a, ()> {
        let calls = calls.iter().cloned().collect();
        self.lock()
            .links
            .insert(child.clone(), (parent.clone(), calls));
        ready(())
    }

    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        let mut k = self.lock();
        for s in sessions {
            k.texts.remove(s);
            k.gone.remove(s);
            k.links.remove(s);
        }
        k.links.retain(|_, (parent, _)| !sessions.contains(parent));
        ready(())
    }
}
