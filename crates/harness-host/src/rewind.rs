// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Rewind (AGT-18, AGT-19): go back to before a turn, taking back the
//! conversation (a fork with reason `rewind`), the files the turns since
//! changed, or both; and undo a rewind's file changes once, within a day.
//! Every call needs a person's user-action token; the preview needs none
//! and changes nothing.

mod files;

use crate::api::decide_error;
use crate::exec::lock;
use crate::host::{Host, Inner, Slot};
use crate::types::*;
use crate::user_actions::Target;
use crate::{KeptChange, RewindReport};
use files::{Plan, Walk};
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_loop::Input as LoopInput;
use harness_policy::{may_answer, UserActionToken};
use std::sync::Arc;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// How long a rewind can be undone.
const UNDO_FOR_MS: u64 = 86_400_000;

/// The session's own events.
fn own(slot: &Slot) -> Vec<SessionEvent> {
    let lp = lock(&slot.lp);
    let mine = lp.events().iter().filter(|e| e.session == slot.id);
    mine.cloned().collect()
}

/// The next rewind id of a log: `rwd_0001`, `rwd_0002`, …
fn next_id(events: &[SessionEvent]) -> String {
    let n = events
        .iter()
        .filter(|e| matches!(e.event, Event::Rewound(_)))
        .count();
    format!("rwd_{:04}", n + 1)
}

impl Inner {
    /// A session the caller may rewind: the shell or its app, allowed to
    /// answer for it, with no turn open.
    async fn rewindable(
        self: &Arc<Self>,
        caller: &Caller,
        session: &SessionId,
    ) -> Result<(Arc<Slot>, Vec<SessionEvent>), HostError> {
        let slot = self.load(caller, session).await?;
        may_answer(&caller.scope, &slot.app).map_err(decide_error)?;
        self.refuse_child(&slot)?;
        let events = own(&slot);
        let open = events.iter().rev().find_map(|e| match e.event {
            Event::TurnStart(_) => Some(true),
            Event::TurnEnd(_) => Some(false),
            _ => None,
        });
        if open == Some(true) {
            return Err(HostError::NotAtTurnBoundary);
        }
        Ok((slot, events))
    }

    /// Append `rewound` to `slot`'s session.
    async fn record(self: &Arc<Self>, slot: &Arc<Slot>, rewound: Rewound) {
        self.apply(slot, LoopInput::Notice(Event::Rewound(rewound)))
            .await;
    }

    /// A preview or a rewind, with the token already checked when `real`.
    async fn rewind(
        self: &Arc<Self>,
        caller: &Caller,
        session: &SessionId,
        before: &TurnId,
        what: RewindWhat,
        token: Option<&UserActionToken>,
    ) -> Result<RewindReport, HostError> {
        let read_at = self.purges();
        let (slot, events) = self.rewindable(caller, session).await?;
        let plan = Plan::of(&events, before, &self.undone_in(session))?;
        if let Some(token) = token {
            let target = Target::Rewind {
                before: before.clone(),
                what: what.clone(),
            };
            if !self
                .deps
                .scopes
                .verify_action(caller, token, session, &target)
            {
                return Err(HostError::MissingUserAction);
            }
        }
        let real = token.is_some();
        let stopped = if real {
            self.stop_since(&slot, &plan).await
        } else {
            self.running_since(&slot, &plan)
        };
        let goes_on = match (&what, real) {
            (RewindWhat::Files, _) => slot.clone(),
            (_, false) => slot.clone(),
            (_, true) => {
                let at = ForkPoint::BeforeTurn(before.clone());
                let fork = self
                    .fork_at(&slot, &at, ForkReason::Rewind, read_at)
                    .await?;
                self.slot(&fork).ok_or(HostError::NotFound)?
            }
        };
        let id = next_id(&own(&goes_on));
        let (walk, failed) = match &what {
            RewindWhat::Conversation => (Walk::not_requested(&plan), None),
            _ => {
                let under = real.then(|| (goes_on.id.clone(), id.clone()));
                match self.walk(&slot.app, &plan, under.as_ref()).await {
                    Ok(walk) => (walk, None),
                    Err((walk, e)) => (walk, Some(e)),
                }
            }
        };
        // A walk that failed part way is still recorded when it was real,
        // so the fork it may have made, and what it undid, are not lost.
        let failed = match failed {
            Some(e) if !real => return Err(e),
            failed => failed,
        };
        let report = RewindReport {
            rewind: real.then(|| id.clone()),
            session: goes_on.id.clone(),
            undone: walk.undone.clone(),
            kept: walk.kept.clone(),
            not_reversible: plan.not_reversible,
            stopped,
        };
        if real {
            let rewound = Rewound {
                rewind: id,
                before: before.clone(),
                what,
                from: (goes_on.id != slot.id).then(|| slot.id.clone()),
                undone: walk.undone,
                kept: u32::try_from(walk.kept.len()).unwrap_or(u32::MAX),
                not_reversible: plan.not_reversible,
                stopped,
                undoes: None,
                by: caller.decider(),
            };
            self.record(&goes_on, rewound).await;
        }
        match failed {
            Some(e) => Err(e),
            None => Ok(report),
        }
    }
}

impl Host {
    /// What a rewind to before `before` would do; changes nothing.
    pub fn rewind_preview(
        &self,
        caller: &Caller,
        session: &SessionId,
        before: &TurnId,
        what: RewindWhat,
    ) -> Fut<'_, RewindReport> {
        let (me, caller, session, before) = (
            self.0.clone(),
            caller.clone(),
            session.clone(),
            before.clone(),
        );
        Box::pin(async move { me.rewind(&caller, &session, &before, what, None).await })
    }

    /// Go back to before `before`: a fork that goes on without that turn
    /// and the ones after it (`both`, `conversation`), and the files they
    /// changed put back (`both`, `files`). Needs a person's token for
    /// [`Target::Rewind`] of this `before` and `what`.
    pub fn rewind_session(
        &self,
        caller: &Caller,
        session: &SessionId,
        before: &TurnId,
        what: RewindWhat,
        token: &UserActionToken,
    ) -> Fut<'_, RewindReport> {
        let (me, caller, session, before, token) = (
            self.0.clone(),
            caller.clone(),
            session.clone(),
            before.clone(),
            token.clone(),
        );
        Box::pin(async move { (me.rewind(&caller, &session, &before, what, Some(&token))).await })
    }

    /// Undo the file changes of rewind `rewind`, recorded in `session`,
    /// once and within 24 hours. Needs a person's token for
    /// [`Target::RewindUndo`].
    pub fn rewind_undo(
        &self,
        caller: &Caller,
        session: &SessionId,
        rewind: &str,
        token: &UserActionToken,
    ) -> Fut<'_, RewindReport> {
        let (me, caller, session, rewind, token) = (
            self.0.clone(),
            caller.clone(),
            session.clone(),
            rewind.to_owned(),
            token.clone(),
        );
        Box::pin(async move {
            let (slot, events) = me.rewindable(&caller, &session).await?;
            let found = events.iter().find_map(|e| match &e.event {
                Event::Rewound(r) if r.rewind == rewind && r.undoes.is_none() => {
                    Some((e.at, r.clone()))
                }
                _ => None,
            });
            let (at, was) = found.ok_or(HostError::NotFound)?;
            let undone_before = events.iter().any(
                |e| matches!(&e.event, Event::Rewound(r) if r.undoes.as_deref() == Some(&rewind)),
            );
            if undone_before || me.now().saturating_sub(at) > UNDO_FOR_MS {
                return Err(HostError::NotFound);
            }
            let target = Target::RewindUndo {
                rewind: rewind.clone(),
            };
            if !me
                .deps
                .scopes
                .verify_action(&caller, &token, &session, &target)
            {
                return Err(HostError::MissingUserAction);
            }
            let id = next_id(&events);
            let walk = me.walk_back(&slot, &was, &id).await?;
            let kept: Vec<KeptChange> = walk.kept;
            let rewound = Rewound {
                rewind: id.clone(),
                before: was.before.clone(),
                what: was.what.clone(),
                from: None,
                undone: walk.undone.clone(),
                kept: u32::try_from(kept.len()).unwrap_or(u32::MAX),
                not_reversible: 0,
                stopped: 0,
                undoes: Some(rewind),
                by: caller.decider(),
            };
            me.record(&slot, rewound).await;
            Ok(RewindReport {
                rewind: Some(id),
                session: slot.id.clone(),
                undone: walk.undone,
                kept,
                not_reversible: 0,
                stopped: 0,
            })
        })
    }
}
