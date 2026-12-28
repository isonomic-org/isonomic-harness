// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session store that follows a fault plan, for tests of what the host
//! does when its store fails, hangs or panics.

use crate::store::{SessionMeta, SessionStore, StoreError};
use harness_core::fault::{never, Fault, FaultPlan};
use harness_core::future::{ready, BoxFuture};
use harness_core::{AppId, Seq, SessionEvent, SessionId};
use std::sync::{Arc, Mutex};

/// A session store that follows a fault plan. Operation names: `append`,
/// `read`, `put_meta`, `get_meta`, `list_meta`, `purge`. `only` narrows
/// `append` faults to batches holding an event of that type name.
pub struct FaultyStore<S: SessionStore> {
    /// The store behind it.
    pub inner: S,
    /// The plan.
    pub plan: Arc<FaultPlan>,
    /// The event type an `append` fault needs in the batch; `None`: any.
    pub only: Option<&'static str>,
    /// A session whose `read` always fails; `None`: none.
    pub unreadable: Mutex<Option<SessionId>>,
}

impl<S: SessionStore> FaultyStore<S> {
    /// Wrap a store with an empty plan.
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            plan: Arc::new(FaultPlan::new()),
            only: None,
            unreadable: Mutex::new(None),
        }
    }

    /// Follow the plan for one call of `op`: `Some` is what the call
    /// returns instead of its work.
    fn fault<'a, T: Send + 'static>(
        &self,
        op: &str,
    ) -> Option<BoxFuture<'a, Result<T, StoreError>>> {
        match self.plan.next(op)? {
            Fault::Fail => Some(ready(Err(store_fault()))),
            Fault::Hang => Some(never()),
            Fault::Panic => panic!("fault plan: {op}"),
        }
    }
}

/// The failure a faulted store call returns: `StoreError::Backend("fault plan")`.
pub fn store_fault() -> StoreError {
    StoreError::Backend("fault plan".into())
}

impl<S: SessionStore> SessionStore for FaultyStore<S> {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        let narrowed = self
            .only
            .is_some_and(|name| !events.iter().any(|e| e.event.type_name() == name));
        if narrowed {
            self.plan.pass("append");
        } else if let Some(f) = self.fault("append") {
            return f;
        }
        self.inner.append(session, events)
    }

    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
        if let Some(f) = self.fault("read") {
            return f;
        }
        let unreadable = self.unreadable.lock().unwrap_or_else(|p| p.into_inner());
        if unreadable.as_ref() == Some(session) {
            return ready(Err(store_fault()));
        }
        self.inner.read(session, after, limit)
    }

    fn put_meta<'a>(&'a self, meta: &'a SessionMeta) -> BoxFuture<'a, Result<(), StoreError>> {
        self.fault("put_meta")
            .unwrap_or_else(|| self.inner.put_meta(meta))
    }

    fn get_meta<'a>(
        &'a self,
        session: &'a SessionId,
    ) -> BoxFuture<'a, Result<Option<SessionMeta>, StoreError>> {
        self.fault("get_meta")
            .unwrap_or_else(|| self.inner.get_meta(session))
    }

    fn list_meta<'a>(
        &'a self,
        owner: Option<&'a AppId>,
        after: Option<&'a SessionId>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
        self.fault("list_meta")
            .unwrap_or_else(|| self.inner.list_meta(owner, after, limit))
    }

    fn search<'a>(
        &'a self,
        query: &'a harness_core::search::SessionQuery,
    ) -> BoxFuture<'a, Result<harness_core::search::SessionHits, StoreError>> {
        self.fault("search")
            .unwrap_or_else(|| self.inner.search(query))
    }

    fn purge<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<u64, StoreError>> {
        self.fault("purge")
            .unwrap_or_else(|| self.inner.purge(sessions))
    }

    fn replace<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        self.fault("replace")
            .unwrap_or_else(|| self.inner.replace(session, events))
    }
}
