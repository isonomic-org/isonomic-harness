// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Stopping helpers. Cancellation flows down only: cancelling a session
//! first cancels the turns of the helpers under it, deepest first, and
//! archiving it does the same and archives them with it. The person may stop one helper; its parent's
//! call then ends with what the helper had said so far, and the parent
//! goes on. A helper takes no input from any caller.

use crate::api::decide_error;
use crate::exec::lock;
use crate::host::{Host, Inner, Slot};
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_loop::Input as LoopInput;
use harness_policy::may_answer;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

impl Inner {
    /// `Unauthorized` for a helper: its only input is its task.
    pub(crate) fn refuse_child(&self, slot: &Slot) -> Result<(), HostError> {
        match slot.cfg.preset.class {
            SessionClass::Delegated => Err(HostError::Unauthorized),
            _ => Ok(()),
        }
    }

    /// Mark a session archived or not, in its row.
    pub(crate) async fn set_archived(&self, slot: &Slot, archived: bool) -> Result<(), HostError> {
        if slot.purged.load(SeqCst) {
            return Err(HostError::NotFound);
        }
        let meta = {
            let mut m = lock(&slot.meta);
            m.archived = archived;
            m.clone()
        };
        // A purge that comes as the row is written takes the row.
        match self.put_row(slot, &meta).await? {
            true => Ok(()),
            false => Err(HostError::NotFound),
        }
    }

    /// Every stored helper session under `session`, running or not: its
    /// helpers, theirs, and so on.
    pub(crate) async fn helpers_of(
        &self,
        app: &AppId,
        session: &SessionId,
    ) -> Result<Vec<SessionId>, HostError> {
        let metas = harness_log::all_meta(&*self.deps.store, Some(app)).await?;
        let mut out: Vec<SessionId> = Vec::new();
        let mut level = vec![session.clone()];
        while !level.is_empty() {
            let under = |m: &&harness_log::SessionMeta| {
                (m.parent.as_ref()).is_some_and(|p| level.contains(&p.session))
            };
            let found: Vec<SessionId> = metas.iter().filter(under).map(|m| m.id.clone()).collect();
            out.extend(found.iter().cloned());
            level = found;
        }
        Ok(out)
    }

    /// Cancel the turns of every helper that runs under `session`,
    /// deepest first.
    pub(crate) async fn stop_helpers(self: &Arc<Self>, session: &SessionId) {
        for (_, child) in self.helpers.under(session) {
            if let Some(slot) = self.slot(&child) {
                self.apply(&slot, LoopInput::Cancel).await;
            }
        }
    }
}

impl Host {
    /// The person stops the helper of the parent's `delegate_task` call:
    /// its turn ends, the call ends with `delegate.stopped` and what the
    /// helper said so far, and the parent's turn goes on. The shell or the
    /// parent's owning app, as for answering; a call that is not open, or
    /// a session of another app, is `NotFound`.
    pub fn stop_child(&self, caller: &Caller, parent: &SessionId, call: &CallId) -> Fut<'_, ()> {
        let (me, caller) = (self.0.clone(), caller.clone());
        let key = (parent.clone(), call.clone());
        Box::pin(async move {
            // Another app's session is not found: its existence is not told.
            let slot = me.slot(&key.0).filter(|s| caller.scope.sees(&s.app));
            let slot = slot.ok_or(HostError::NotFound)?;
            may_answer(&caller.scope, &slot.app).map_err(decide_error)?;
            let (child, submitted) = {
                let mut runs = lock(&me.helpers.runs);
                let run = runs.get_mut(&key).filter(|r| !r.ended);
                let run = run.ok_or(HostError::NotFound)?;
                let child = run.child.clone().ok_or(HostError::NotFound)?;
                run.stopped = true;
                (child, run.submitted.clone())
            };
            if !*lock(&submitted) {
                return Ok(());
            }
            let child = me.slot(&child).ok_or(HostError::NotFound)?;
            me.stop_helpers(&child.id).await;
            me.apply(&child, LoopInput::Cancel).await;
            Ok(())
        })
    }
}
