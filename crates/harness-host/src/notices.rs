// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The host's own notices through the device's notifier, apart from the
//! `notify` tool and its allowance: `Finished: TITLE` when a turn ends
//! more than a minute after it started, and `Needs your answer: TITLE`
//! once each time a session starts waiting on the person. Helpers post
//! none; the notifier decides whether the window is in front.

use crate::exec::lock;
use crate::host::{Inner, Slot};
use harness_core::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

/// A turn this long, or longer, ends with a notice.
const LONG_TURN_MS: Millis = 60_000;

/// When each session's turn started, and the sessions waiting now.
#[derive(Default)]
pub(crate) struct Notices {
    started: Mutex<BTreeMap<SessionId, Millis>>,
    waiting: Mutex<BTreeSet<SessionId>>,
}

impl Inner {
    /// A saved event: the notice it calls for, if any, is posted.
    pub(crate) fn notice(&self, slot: &Slot, e: &SessionEvent) {
        let Some(notifier) = self.deps.notifier.clone() else {
            return;
        };
        if slot.cfg.preset.class == SessionClass::Delegated {
            return;
        }
        let n = &self.notices;
        let body = match &e.event {
            Event::TurnStart(_) => {
                lock(&n.started).insert(slot.id.clone(), e.at);
                lock(&n.waiting).remove(&slot.id);
                None
            }
            Event::TurnEnd(_) => {
                let began = lock(&n.started).remove(&slot.id);
                lock(&n.waiting).remove(&slot.id);
                began
                    .filter(|b| e.at.saturating_sub(*b) > LONG_TURN_MS)
                    .map(|_| "Finished")
            }
            Event::ApprovalRequest(_) | Event::Question(_) => lock(&n.waiting)
                .insert(slot.id.clone())
                .then_some("Needs your answer"),
            Event::ApprovalDecision(_) | Event::Answer(_) => {
                lock(&n.waiting).remove(&slot.id);
                None
            }
            _ => None,
        };
        let Some(body) = body else {
            return;
        };
        if !notifier.enabled(&slot.app) {
            return;
        }
        let title = lock(&slot.meta).title.clone();
        let body = format!("{body}: {}", title.as_deref().unwrap_or("Untitled"));
        let (app, session) = (slot.app.clone(), slot.id.clone());
        self.deps.spawner.spawn(Box::pin(async move {
            let heading = app.as_str().to_owned();
            notifier.post(&app, &session, &heading, &body).await;
        }));
    }
}
