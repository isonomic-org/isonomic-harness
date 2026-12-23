// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Context use: a compaction on request, and the latest context report.

use crate::exec::lock;
use crate::host::Host;
use crate::sessions::refused;
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_loop::{ContextReport, Input as LoopInput, Output, Report};

impl Host {
    /// Marks a session for a compaction before its next reply, and says
    /// what it is expected to save. For the shell, and for a first-party
    /// app on its own session; others get `Unauthorized`. `Busy` while a
    /// turn runs, `NothingToCompact` when there is nothing to gain. The
    /// mark is lost when the session is unloaded.
    pub fn compact_session(
        &self,
        caller: &Caller,
        id: &SessionId,
    ) -> BoxFuture<'_, Result<CompactReport, HostError>> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let slot = match &caller.scope {
                Scope::Shell => me.load(&caller, &id).await?,
                Scope::App {
                    kind: AppKind::FirstParty,
                    ..
                } => me.owned(&caller, &id).await?,
                Scope::App { .. } => return Err(HostError::Unauthorized),
            };
            let outs = me.apply(&slot, LoopInput::Compact).await;
            if let Some(e) = refused(&outs) {
                return Err(e);
            }
            let accepted = outs.iter().find_map(|o| match o {
                Output::Report(Report::CompactAccepted {
                    tokens_now,
                    tokens_expected,
                }) => Some(CompactReport {
                    tokens_now: *tokens_now,
                    tokens_expected: *tokens_expected,
                }),
                _ => None,
            });
            accepted.ok_or(HostError::SessionFailed)
        })
    }

    /// The latest context report of a session: how full the model's
    /// context is. Loads the session when it is not loaded; `None` until
    /// the first step after that. Whoever may open the session may read
    /// it.
    pub fn context_report(
        &self,
        caller: &Caller,
        id: &SessionId,
    ) -> BoxFuture<'_, Result<Option<ContextReport>, HostError>> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        Box::pin(async move {
            let slot = me.load(&caller, &id).await?;
            let latest = lock(&slot.hub.context).clone();
            Ok(latest)
        })
    }
}
