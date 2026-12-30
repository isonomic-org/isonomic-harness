// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The storage trait, an in-memory implementation, and [`contract`], the
//! suite every implementation passes.

pub mod contract;

use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// Why a store call failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// The events do not continue the session's sequence.
    Conflict {
        /// The seq the store expected next.
        expected: Seq,
        /// The seq it was given.
        found: Seq,
    },
    /// The session is not in the store.
    NotFound,
    /// Anything else, from the engine's storage.
    Backend(String),
}

impl core::fmt::Display for StoreError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            StoreError::Conflict { expected, found } => {
                write!(f, "append conflict: expected seq {expected}, found {found}")
            }
            StoreError::NotFound => f.write_str("session not found"),
            StoreError::Backend(e) => write!(f, "store: {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

/// A registry row: what the host knows about a session besides its log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionMeta {
    /// The session.
    pub id: SessionId,
    /// Its owner app.
    pub app: AppId,
    /// Its class.
    pub class: SessionClass,
    /// The preset it was created from.
    pub preset: PresetRef,
    /// The latest title.
    pub title: Option<String>,
    /// Its status.
    pub status: Status,
    /// Archived by the person.
    pub archived: bool,
    /// The session and seq it was forked from.
    pub forked_from: Option<(SessionId, Seq)>,
    /// Created at.
    pub created_at: Millis,
    /// Last event at.
    pub updated_at: Millis,
    /// The model picked for the session at creation (`session.start`'s
    /// `model`); `None` when it runs on its preset's model.
    pub model: Option<String>,
    /// For a helper: the session and call that delegated to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ParentRef>,
}

/// Where session logs and registry rows live. The engine implements it over
/// an append-only table; [`MemoryStore`] is the in-memory version.
pub trait SessionStore: Send + Sync {
    /// Append events after the session's last seq, atomically. Refuses a gap
    /// or an overwrite with [`StoreError::Conflict`].
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>>;

    /// Up to `limit` events with `seq > after`, in order.
    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>>;

    /// Write a registry row.
    fn put_meta<'a>(&'a self, meta: &'a SessionMeta) -> BoxFuture<'a, Result<(), StoreError>>;

    /// One session's registry row; `None` when the store has no row for it.
    fn get_meta<'a>(
        &'a self,
        session: &'a SessionId,
    ) -> BoxFuture<'a, Result<Option<SessionMeta>, StoreError>>;

    /// One page of registry rows, optionally for one owner app: up to
    /// `limit` rows in ascending order of session id, starting after the
    /// id `after` (from the first row when `None`). An empty page means
    /// there are no more rows. [`all_meta`] reads every page.
    fn list_meta<'a>(
        &'a self,
        owner: Option<&'a AppId>,
        after: Option<&'a SessionId>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>>;

    /// Delete sessions' logs and rows. Returns how many events went.
    fn purge<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<u64, StoreError>>;

    /// Write `events` over the stored events of the same `seq`. Every event
    /// must already exist with the same type. Used only to remove text
    /// ([`crate::capture::redaction`]). The default refuses.
    fn replace<'a>(
        &'a self,
        _session: &'a SessionId,
        _events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async { Err(StoreError::Backend("replace is not supported".into())) })
    }

    /// Search the text of stored sessions by the rules of
    /// [`crate::search`]: only the person's messages and the replies'
    /// text, of interactive sessions of `query.owner`. The default answers
    /// an empty page, so a store without an index still builds; the store
    /// suite's search cases fail on it.
    fn search<'a>(
        &'a self,
        query: &'a harness_core::search::SessionQuery,
    ) -> BoxFuture<'a, Result<harness_core::search::SessionHits, StoreError>> {
        let _ = query;
        ready(Ok(Default::default()))
    }
}

/// How many registry rows [`all_meta`] asks for at a time.
pub const META_PAGE: usize = 256;

/// Every registry row, optionally for one owner app, in ascending order of
/// session id: [`SessionStore::list_meta`] page by page, [`META_PAGE`] rows
/// at a time, so no single store call answers the whole registry.
pub fn all_meta<'a>(
    store: &'a dyn SessionStore,
    owner: Option<&'a AppId>,
) -> BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
    Box::pin(async move {
        let mut rows: Vec<SessionMeta> = Vec::new();
        loop {
            let after = rows.last().map(|m| m.id.clone());
            let page = store.list_meta(owner, after.as_ref(), META_PAGE).await?;
            if page.is_empty() {
                return Ok(rows);
            }
            // A page that does not move past the last row would never end.
            let mut last = after.as_ref();
            for m in &page {
                if last.is_some_and(|l| &m.id <= l) {
                    return Err(StoreError::Backend(
                        "registry rows are not in ascending order of session id".into(),
                    ));
                }
                last = Some(&m.id);
            }
            rows.extend(page);
        }
    })
}

/// An in-memory [`SessionStore`].
#[derive(Debug, Default)]
pub struct MemoryStore {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    logs: BTreeMap<SessionId, Vec<SessionEvent>>,
    meta: BTreeMap<SessionId, SessionMeta>,
}

impl MemoryStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Every event of a session, synchronously (for tests and tools).
    pub fn events(&self, session: &SessionId) -> Vec<SessionEvent> {
        self.lock().logs.get(session).cloned().unwrap_or_default()
    }

    /// Every session with a log.
    pub fn sessions(&self) -> Vec<SessionId> {
        self.lock().logs.keys().cloned().collect()
    }
}

impl SessionStore for MemoryStore {
    fn append<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        let mut inner = self.lock();
        let first = (inner.logs.get(session))
            .and_then(|log| log.last())
            .map_or(1, |e| e.seq + 1);
        for (next, e) in (first..).zip(events) {
            if e.seq != next || &e.session != session {
                return ready(Err(StoreError::Conflict {
                    expected: next,
                    found: e.seq,
                }));
            }
        }
        // Only a batch that is taken makes the session known.
        let log = inner.logs.entry(session.clone()).or_default();
        log.extend_from_slice(events);
        ready(Ok(()))
    }

    fn read<'a>(
        &'a self,
        session: &'a SessionId,
        after: Seq,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionEvent>, StoreError>> {
        let inner = self.lock();
        let Some(log) = inner.logs.get(session) else {
            return ready(Err(StoreError::NotFound));
        };
        let start = usize::try_from(after).unwrap_or(usize::MAX).min(log.len());
        let end = start.saturating_add(limit).min(log.len());
        ready(Ok(log[start..end].to_vec()))
    }

    fn put_meta<'a>(&'a self, meta: &'a SessionMeta) -> BoxFuture<'a, Result<(), StoreError>> {
        self.lock().meta.insert(meta.id.clone(), meta.clone());
        ready(Ok(()))
    }

    fn get_meta<'a>(
        &'a self,
        session: &'a SessionId,
    ) -> BoxFuture<'a, Result<Option<SessionMeta>, StoreError>> {
        ready(Ok(self.lock().meta.get(session).cloned()))
    }

    fn list_meta<'a>(
        &'a self,
        owner: Option<&'a AppId>,
        after: Option<&'a SessionId>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<SessionMeta>, StoreError>> {
        use core::ops::Bound::{Excluded, Unbounded};
        let inner = self.lock();
        let from = after.map_or(Unbounded, Excluded);
        let rows = inner
            .meta
            .range::<SessionId, _>((from, Unbounded))
            .map(|(_, m)| m)
            .filter(|m| owner.is_none_or(|o| &m.app == o))
            .take(limit)
            .cloned()
            .collect();
        ready(Ok(rows))
    }

    fn search<'a>(
        &'a self,
        query: &'a harness_core::search::SessionQuery,
    ) -> BoxFuture<'a, Result<harness_core::search::SessionHits, StoreError>> {
        let inner = self.lock();
        let all: Vec<(SessionMeta, Vec<SessionEvent>)> = inner
            .meta
            .values()
            .map(|m| {
                (
                    m.clone(),
                    inner.logs.get(&m.id).cloned().unwrap_or_default(),
                )
            })
            .collect();
        ready(crate::search::scan(&all, query))
    }

    fn replace<'a>(
        &'a self,
        session: &'a SessionId,
        events: &'a [SessionEvent],
    ) -> BoxFuture<'a, Result<(), StoreError>> {
        let mut inner = self.lock();
        let Some(log) = inner.logs.get_mut(session) else {
            return ready(Err(StoreError::NotFound));
        };
        let at = |e: &SessionEvent| {
            let i = usize::try_from(e.seq).ok()?.checked_sub(1)?;
            let old = log.get(i)?;
            let same = old.seq == e.seq && old.event.type_name() == e.event.type_name();
            (same && &e.session == session).then_some(i)
        };
        // All or nothing: every event must stand over one of its type.
        let Some(places) = events.iter().map(at).collect::<Option<Vec<_>>>() else {
            let why = "an event to replace is not stored as given";
            return ready(Err(StoreError::Backend(why.into())));
        };
        for (i, e) in places.into_iter().zip(events) {
            log[i] = e.clone();
        }
        ready(Ok(()))
    }

    fn purge<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, Result<u64, StoreError>> {
        let mut inner = self.lock();
        let mut gone = 0;
        for s in sessions {
            gone += inner.logs.remove(s).map_or(0, |l| l.len() as u64);
            inner.meta.remove(s);
        }
        ready(Ok(gone))
    }
}
