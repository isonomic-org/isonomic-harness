// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Plan mode (`docs/agents.md`): the person turns it on or off; the loop
//! writes the change as a `session.status` and tells the model by notice.

use crate::api::decide_error;
use crate::host::Host;
use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_loop::Input as LoopInput;
use harness_policy::may_answer;

impl Host {
    /// Turn plan mode on or off. The shell or the session's owning app
    /// only, as for answering. A change during a step applies from the
    /// next step; the same mode again changes nothing.
    pub fn set_mode(
        &self,
        caller: &Caller,
        session: &SessionId,
        mode: Mode,
    ) -> BoxFuture<'_, Result<(), HostError>> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), session.clone());
        Box::pin(async move {
            let slot = me.load(&caller, &id).await?;
            may_answer(&caller.scope, &slot.app).map_err(decide_error)?;
            me.refuse_child(&slot)?;
            me.apply(&slot, LoopInput::Mode(mode)).await;
            Ok(())
        })
    }
}
