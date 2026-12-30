// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The attention feed (AGT-23): one item each time what a session needs
//! from the person changes, with its id, title, kind and time and nothing
//! else. The host keeps the latest item per session that is not
//! `Cleared`, so a late subscriber starts from those.

use crate::agent_types::{AttentionItem, AttentionKind};
use crate::exec::lock;
use crate::host::{Host, Slot};
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, Weak};
use std::task::{Poll, Waker};

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// The kind of item an event gives; `pending`: the session has a kept
/// item that is not `Cleared`.
pub fn attention_of(event: &SessionEvent, pending: bool) -> Option<AttentionKind> {
    let cleared = pending.then_some(AttentionKind::Cleared);
    match &event.event {
        Event::TurnEnd(t) => match t.stop {
            TurnStop::Done => Some(AttentionKind::Done),
            TurnStop::Failed | TurnStop::Rejected | TurnStop::Refused => {
                Some(AttentionKind::Failed)
            }
            TurnStop::Budget => Some(AttentionKind::Limit),
            _ => cleared,
        },
        Event::ApprovalRequest(_) => Some(AttentionKind::NeedsApproval),
        Event::Question(_) => Some(AttentionKind::NeedsAnswer),
        Event::ApprovalDecision(_) | Event::Answer(_) | Event::TurnStart(_) => cleared,
        _ => None,
    }
}

/// One subscriber's queue.
struct Queue {
    /// Its app; `None` for the shell, which sees every session.
    app: Option<AppId>,
    items: Mutex<VecDeque<AttentionItem>>,
    waker: Mutex<Option<Waker>>,
}

/// The kept items and the subscribers.
#[derive(Default)]
pub(crate) struct Attention {
    kept: Mutex<BTreeMap<SessionId, (AppId, AttentionItem)>>,
    queues: Mutex<Vec<Weak<Queue>>>,
}

impl Attention {
    /// A saved event of a session that is not a helper.
    pub(crate) fn saw(&self, slot: &Slot, e: &SessionEvent) {
        if slot.cfg.preset.class == SessionClass::Delegated {
            return;
        }
        let pending = lock(&self.kept).contains_key(&slot.id);
        let Some(kind) = attention_of(e, pending) else {
            return;
        };
        let item = AttentionItem {
            session: slot.id.clone(),
            title: lock(&slot.meta).title.clone(),
            kind,
            at: e.at,
        };
        self.publish(&slot.app, item);
    }

    /// A purged session's kept item is cleared.
    pub(crate) fn purged(&self, session: &SessionId, at: Millis) {
        let kept = lock(&self.kept).get(session).cloned();
        if let Some((app, item)) = kept {
            let cleared = AttentionItem {
                kind: AttentionKind::Cleared,
                at,
                ..item
            };
            self.publish(&app, cleared);
        }
    }

    fn publish(&self, app: &AppId, item: AttentionItem) {
        {
            let mut kept = lock(&self.kept);
            match item.kind {
                AttentionKind::Cleared => kept.remove(&item.session),
                _ => kept.insert(item.session.clone(), (app.clone(), item.clone())),
            };
        }
        let mut queues = lock(&self.queues);
        queues.retain(|q| q.strong_count() > 0);
        for q in queues.iter().filter_map(Weak::upgrade) {
            if q.app.as_ref().is_some_and(|a| a != app) {
                continue;
            }
            lock(&q.items).push_back(item.clone());
            if let Some(w) = lock(&q.waker).take() {
                w.wake();
            }
        }
    }

    fn subscribe(&self, app: Option<AppId>) -> AttentionFeed {
        let mut start: Vec<AttentionItem> = lock(&self.kept)
            .values()
            .filter(|(a, _)| app.as_ref().is_none_or(|mine| mine == a))
            .map(|(_, item)| item.clone())
            .collect();
        start.sort_by_key(|i| i.at);
        let queue = Arc::new(Queue {
            app,
            items: Mutex::new(start.into()),
            waker: Mutex::new(None),
        });
        lock(&self.queues).push(Arc::downgrade(&queue));
        AttentionFeed { queue }
    }
}

/// A stream of attention items: the kept ones, oldest first, then live
/// ones. [`AttentionFeed::next`] waits for the next one.
pub struct AttentionFeed {
    queue: Arc<Queue>,
}

impl AttentionFeed {
    /// The next item.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> BoxFuture<'_, Option<AttentionItem>> {
        let q = self.queue.clone();
        Box::pin(std::future::poll_fn(move |cx| {
            if let Some(item) = lock(&q.items).pop_front() {
                return Poll::Ready(Some(item));
            }
            *lock(&q.waker) = Some(cx.waker().clone());
            Poll::Pending
        }))
    }

    /// The items waiting now, without waiting for more.
    pub fn ready(&mut self) -> Vec<AttentionItem> {
        lock(&self.queue.items).drain(..).collect()
    }
}

impl Host {
    /// A feed of attention items: an app gets its own sessions', the
    /// shell every session's.
    pub fn subscribe_attention(&self, caller: &Caller) -> Fut<'_, AttentionFeed> {
        let (me, caller) = (self.0.clone(), caller.clone());
        Box::pin(async move {
            let app = match &caller.scope {
                Scope::Shell => None,
                Scope::App { app, .. } => Some(app.clone()),
            };
            Ok(me.attention.subscribe(app))
        })
    }
}
