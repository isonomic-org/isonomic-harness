// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A fork at a turn boundary, for `fork_session` and a rewind.

use crate::exec::lock;
use crate::host::{Inner, Slot};
use crate::purge::Read;
use crate::sessions::boundary;
use crate::types::*;
use harness_core::*;
use harness_log::SessionMeta;
use harness_loop::Session;
use std::sync::Arc;

impl Inner {
    /// Fork `slot`'s session at `at` into an independent session, with
    /// `reason`; `read_at` is `purges()` before its log was read.
    pub(crate) async fn fork_at(
        self: &Arc<Self>,
        slot: &Arc<Slot>,
        at: &ForkPoint,
        reason: ForkReason,
        read_at: u64,
    ) -> Result<SessionId, HostError> {
        let id = slot.id.clone();
        let events = lock(&slot.lp).events().to_vec();
        let own: Vec<&SessionEvent> = events.iter().filter(|e| e.session == id).collect();
        let seq = match &at {
            ForkPoint::AfterTurn(t) => own
                .iter()
                .find(|e| e.turn.as_ref() == Some(t) && matches!(e.event, Event::TurnEnd(_)))
                .map(|e| e.seq),
            ForkPoint::BeforeTurn(t) => own
                .iter()
                .find(|e| e.turn.as_ref() == Some(t) && matches!(e.event, Event::TurnStart(_)))
                .map(|e| e.seq - 1)
                .filter(|s| boundary(&own, *s)),
        }
        .ok_or(HostError::NotAtTurnBoundary)?;
        let end = events
            .iter()
            .position(|e| e.session == id && e.seq == seq)
            .ok_or(HostError::NotAtTurnBoundary)?;
        let prefix = &events[..=end];
        let parent_meta = lock(&slot.meta).clone();
        let start = events
            .iter()
            .find_map(|e| match (&e.event, e.session == id) {
                (Event::SessionStart(s), true) => Some(s.clone()),
                _ => None,
            })
            .ok_or(HostError::NotFound)?;
        let child = self.new_id().await?;
        let now = self.now();
        let forked = Forked {
            from: id.clone(),
            at_seq: seq,
            after_turn: match &at {
                ForkPoint::AfterTurn(t) => Some(t.clone()),
                ForkPoint::BeforeTurn(_) => None,
            },
            reason,
        };
        let (lp, outs) = Session::fork(slot.cfg.clone(), child.clone(), start, prefix, forked, now);
        let meta = SessionMeta {
            id: child.clone(),
            forked_from: Some((id.clone(), seq)),
            created_at: now,
            updated_at: now,
            title: parent_meta.title.clone(),
            ..parent_meta
        };
        self.forked(&id, seq, &child, prefix).await;
        let (cfg, opt_in) = (slot.cfg.clone(), slot.location_opt_in);
        let new = self.new_slot(meta, lp, cfg, opt_in, &slot.cfg.preset, Some(&id));
        lock(&new.outbox).extend(outs);
        let new = self.admit(&child, new, Read::Log(read_at))?;
        self.flush(&new).await;
        Ok(child)
    }
}
