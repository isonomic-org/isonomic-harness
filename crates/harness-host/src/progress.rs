// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A running call's output, before its result: published on the live
//! channel as `tool_output` deltas, never stored (`docs/host-api.md`).

use crate::exec::lock;
use crate::host::Host;
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_loop::{Input as LoopInput, Output, Refusal};

impl Host {
    /// Output a running call has so far, for the session's subscribers:
    /// from the owning app for one of its client calls, or from the shell
    /// for any other call (a kit tool's terminal, say). Not recorded. A
    /// call that is not running is `NotFound`; text over [`MESSAGE_MAX`]
    /// bytes is `InvalidInput`.
    pub fn tool_output(
        &self,
        caller: &Caller,
        session: &SessionId,
        call: &CallId,
        text: String,
    ) -> BoxFuture<'_, Result<(), HostError>> {
        let (me, caller, call) = (self.0.clone(), caller.clone(), call.clone());
        let session = session.clone();
        Box::pin(async move {
            if text.len() > MESSAGE_MAX {
                return Err(HostError::InvalidInput(format!(
                    "The output takes {} bytes, more than the {MESSAGE_MAX} allowed.",
                    text.len()
                )));
            }
            let slot = me.load(&caller, &session).await?;
            let kind = lock(&slot.lp).events().iter().find_map(|e| match &e.event {
                Event::ToolCall(c) if c.call == call => Some(c.kind.clone()),
                _ => None,
            });
            let Some(kind) = kind else {
                return Err(HostError::NotFound);
            };
            match &caller.scope {
                Scope::App { app, .. } if app == &slot.app && kind == ToolKind::Client => {}
                Scope::Shell if kind != ToolKind::Client => {}
                Scope::App { app, .. } if app != &slot.app => return Err(HostError::NotFound),
                _ => return Err(HostError::Unauthorized),
            }
            let outs = me
                .apply(&slot, LoopInput::ToolProgress { call, text })
                .await;
            let refused = outs.iter().any(|o| matches!(o, Output::Refused(_)));
            let failed = outs
                .iter()
                .any(|o| matches!(o, Output::Refused(Refusal::SessionFailed)));
            match (failed, refused) {
                (true, _) => Err(HostError::SessionFailed),
                (_, true) => Err(HostError::NotFound),
                _ => Ok(()),
            }
        })
    }
}
