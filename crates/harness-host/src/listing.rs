// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session list: registry rows the caller may see, filtered, newest
//! first, a page at a time.

use crate::exec::lock;
use crate::host::{Host, Slot};
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_log::SessionMeta;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

pub(crate) fn summary(m: &SessionMeta, last_seq: Seq) -> SessionSummary {
    SessionSummary {
        id: m.id.clone(),
        app: m.app.clone(),
        class: m.class.clone(),
        preset: m.preset.clone(),
        title: m.title.clone(),
        status: m.status.clone(),
        archived: m.archived,
        forked_from: m.forked_from.clone(),
        created_at: m.created_at,
        updated_at: m.updated_at,
        last_seq,
        model: m.model.clone(),
        parent: m.parent.clone(),
        interrupted: false,
        repeated: false,
    }
}

/// The most rows of one page of interrupted sessions.
const INTERRUPTED_PAGE: usize = 10;

/// Whether a row passes the class part of `filter`: helpers only when
/// their class is asked for.
fn class_kept(filter: &SessionFilter, m: &SessionMeta) -> bool {
    match &filter.class {
        Some(c) => c == &m.class,
        None => m.class != SessionClass::Delegated,
    }
}

fn last_seq(slot: &Slot) -> Seq {
    let lp = lock(&slot.lp);
    lp.events()
        .iter()
        .rev()
        .find(|e| e.session == slot.id)
        .map_or(0, |e| e.seq)
}

impl Host {
    /// Registry rows the caller may see.
    pub fn list_sessions(
        &self,
        caller: &Caller,
        filter: SessionFilter,
    ) -> Fut<'_, Page<SessionSummary>> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let owner = caller.scope.app().cloned();
            let mut metas = harness_log::all_meta(&*me.deps.store, owner.as_ref()).await?;
            metas.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
            let text = filter.text.as_ref().map(|t| t.to_lowercase());
            let rows: Vec<SessionMeta> = metas
                .into_iter()
                .filter(|m| class_kept(&filter, m))
                .filter(|m| !filter.interrupted || m.class == SessionClass::Interactive)
                .filter(|m| filter.archived.is_none_or(|a| a == m.archived))
                .filter(|m| filter.preset.as_ref().is_none_or(|p| p == &m.preset.id))
                .filter(|m| {
                    text.as_ref()
                        .is_none_or(|t| m.title.as_deref().unwrap_or("").to_lowercase().contains(t))
                })
                .collect();
            let mut marks = Vec::new();
            let rows: Vec<SessionMeta> = match filter.interrupted {
                false => rows,
                true => {
                    // Sealed by one recover, rows tie on `updated_at`: the
                    // turn that was cut off later comes first.
                    let mut kept = Vec::new();
                    for m in rows {
                        let log = me.history(&m).await?;
                        if crate::interrupted::interrupted(&log) {
                            let started = log.iter().rev().find_map(|e| match e.event {
                                Event::TurnStart(_) => Some(e.at),
                                _ => None,
                            });
                            let repeated = crate::interrupted::repeated(&log);
                            kept.push((m, started.unwrap_or(0), repeated));
                        }
                    }
                    kept.sort_by_key(|k| std::cmp::Reverse((k.0.updated_at, k.1)));
                    marks = kept.iter().map(|k| k.2).collect();
                    kept.into_iter().map(|k| k.0).collect()
                }
            };
            let start: usize = filter
                .cursor
                .as_deref()
                .and_then(|c| c.parse().ok())
                .unwrap_or(0);
            let mut limit = if filter.limit == 0 {
                50
            } else {
                filter.limit as usize
            };
            if filter.interrupted {
                limit = limit.min(INTERRUPTED_PAGE);
            }
            let items = (rows.iter().enumerate().skip(start).take(limit))
                .map(|(i, m)| {
                    let mut row = summary(m, me.slot(&m.id).map_or(0, |s| last_seq(&s)));
                    row.interrupted = filter.interrupted;
                    row.repeated = marks.get(i).copied().unwrap_or(false);
                    row
                })
                .collect();
            let end = start.saturating_add(limit);
            let next = (end < rows.len()).then(|| end.to_string());
            Ok(Page { items, next })
        })
    }
}
