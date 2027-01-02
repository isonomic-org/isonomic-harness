// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Earlier conversations (rules MEM-17, MEM-18 and MEM-20): the
//! `session_search` tool over the session store, and the person's own
//! search. The owner is always the caller's app (every app for the
//! shell), never an argument. A store without an index answers nothing
//! (its `search` default), so nothing is found until it has one.

use crate::host::{Deps, Host};
use crate::recall::Recall;
use crate::traits::Spawner;
use crate::types::*;
use crate::types_memory::SessionFound;
use harness_core::future::BoxFuture;
use harness_core::kits::memory::sessions_errors as codes;
use harness_core::search::{SessionHits, SessionLine, SessionQuery, PASSAGE};
use harness_core::*;
use harness_log::SessionStore;
use harness_toolkit::sessions::{query_words, sessions_kit, PastSessions};
use harness_tools::Tool;
use std::sync::Arc;
use std::task::Poll;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// The rows of a page when the caller asks for none.
const PAGE: u32 = 20;
/// The most rows of a page.
const PAGE_MAX: u32 = 100;
/// Time allowed for one session index lookup (MEM-17).
const SEARCH_MS: u64 = 10_000;

/// The page size `limit` asks for: 0 gives 20; 1 to 100 as given.
pub(crate) fn page_size(limit: u32) -> Result<u32, HostError> {
    match limit {
        0 => Ok(PAGE),
        n if n > PAGE_MAX => Err(HostError::InvalidInput(format!(
            "A page holds at most {PAGE_MAX} rows."
        ))),
        n => Ok(n),
    }
}

/// The app's stored conversations, for `session_search`.
struct HostPast {
    store: Arc<dyn SessionStore>,
    clock: Arc<dyn Clock>,
    spawner: Arc<dyn Spawner>,
    recall: Arc<Recall>,
}

impl PastSessions for HostPast {
    fn search<'a>(
        &'a self,
        query: &'a SessionQuery,
    ) -> BoxFuture<'a, Result<SessionHits, &'static str>> {
        Box::pin(async move {
            // Both futures belong to this call. A stop or shorter tool
            // deadline drops both, leaving no task to forward a late hit.
            let started = self.clock.now_ms();
            let expired = || self.clock.now_ms().saturating_sub(started) >= SEARCH_MS;
            let mut timer = self.spawner.sleep(SEARCH_MS);
            let mut answer = self.store.search(query);
            std::future::poll_fn(|cx| {
                // The deadline wins a tie, including a slow poll that
                // started before the cutoff but returned after it.
                if expired() || timer.as_mut().poll(cx).is_ready() {
                    return Poll::Ready(Err(codes::SLOW));
                }
                let result = answer.as_mut().poll(cx);
                if expired() {
                    Poll::Ready(Err(codes::SLOW))
                } else {
                    result.map_err(|_| codes::UNAVAILABLE)
                }
            })
            .await
        })
    }

    fn lines<'a>(
        &'a self,
        owner: &'a AppId,
        session: &'a SessionId,
        before: Option<Seq>,
    ) -> BoxFuture<'a, Option<(Option<String>, Vec<SessionLine>)>> {
        Box::pin(async move {
            let meta = self.store.get_meta(session).await.ok()??;
            if &meta.app != owner || meta.class != SessionClass::Interactive {
                return None;
            }
            let events = self.store.read(session, 0, usize::MAX).await.ok()?;
            let lines = harness_log::search::lines(&events, before);
            Some((meta.title, lines))
        })
    }

    fn open_turn(&self, session: &SessionId) -> Option<Seq> {
        self.recall.open_turn(session)
    }
}

/// `session_search` over the host's store, for a host with the memory kit.
pub(crate) fn tools(deps: &Deps, recall: &Arc<Recall>) -> Vec<Arc<dyn Tool>> {
    sessions_kit(Arc::new(HostPast {
        store: deps.store.clone(),
        clock: deps.clock.clone(),
        spawner: deps.spawner.clone(),
        recall: recall.clone(),
    }))
}

impl Host {
    /// The caller's conversations that hold every word of `text`, newest
    /// first: for an app its own, for the shell every app's. Archived
    /// conversations are found too. Nothing here changes a session or
    /// reaches a model.
    pub fn search_sessions(
        &self,
        caller: &Caller,
        text: &str,
        cursor: Option<String>,
        limit: u32,
    ) -> Fut<'_, Page<SessionFound>> {
        let (me, caller, text) = (self.0.clone(), caller.clone(), text.to_owned());
        Box::pin(async move {
            let limit = page_size(limit)?;
            let words = query_words(&text).map_err(HostError::InvalidInput)?;
            let query = SessionQuery {
                owner: caller.scope.app().cloned(),
                words,
                passage: PASSAGE,
                limit,
                cursor,
                ..SessionQuery::default()
            };
            let found = me.deps.store.search(&query).await.map_err(|e| match e {
                harness_log::StoreError::Backend(m) if m.starts_with("invalid input") => {
                    HostError::InvalidInput(m)
                }
                e => HostError::Store(e),
            })?;
            let mut items = Vec::new();
            for hit in found.hits {
                let Some(meta) = me.deps.store.get_meta(&hit.session).await? else {
                    continue;
                };
                items.push(SessionFound {
                    summary: crate::sessions::summary(&meta, 0),
                    seq: hit.seq,
                    speaker: hit.speaker,
                    passage: hit.passage,
                });
            }
            Ok(Page {
                items,
                next: found.next,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-MEM-20-2
    #[test]
    fn search_page_defaults_to_20_and_caps_at_100() {
        assert_eq!(page_size(0), Ok(20));
        assert_eq!(page_size(20), Ok(20));
        assert_eq!(page_size(100), Ok(100));
        assert!(matches!(page_size(101), Err(HostError::InvalidInput(_))));
    }
}

#[cfg(test)]
mod deadline_tests;
