// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Deciding an approval (`docs/permissions.md`): who may, the token for
//! the card as shown, and the person's reason for a denial.

use crate::api::{decide_error, not_taken, too_long};
use crate::exec::lock;
use crate::host::{Host, Slot};
use crate::types::*;
use crate::user_actions::Target;
use harness_core::future::BoxFuture;
use harness_core::safe::one_line;
use harness_core::*;
use harness_loop::Input as LoopInput;
use harness_policy::token::approval_digest;
use harness_policy::{interpret, may_answer, may_decide};

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

/// The longest reason taken, in bytes, before it is cleaned.
pub const REASON_IN_MAX: usize = 16_384;
/// The longest reason kept, in characters, as one line.
pub const REASON_MAX: usize = 500;

/// What a token must have been minted for to decide `request`: the
/// approval as its card showed it, by the digest of the logged request,
/// its tool and its input.
pub(crate) fn shown(slot: &Slot, request: &ApprovalRequest) -> Target {
    let lp = lock(&slot.lp);
    let call = lp.events().iter().find_map(|e| match &e.event {
        Event::ToolCall(c) if Some(&c.call) == request.call.as_ref() => Some(c.clone()),
        _ => None,
    });
    let (tool, input) = call.map_or((String::new(), Value::Null), |c| (c.tool, c.input));
    Target::Shown {
        approval: request.approval.clone(),
        digest: approval_digest(request, &tool, &input),
    }
}

impl Host {
    /// Decide an approval of a session, with the person's reason for a
    /// denial: it reaches the model as one line of at most 500
    /// characters, and is kept on the decision. A reason over 16,384
    /// bytes is `InvalidInput("reason")`. The token must be one minted
    /// for this approval as its card showed it (`Target::Shown`), inside
    /// its lifetime; otherwise `MissingUserAction`, and the approval
    /// stays pending.
    #[allow(clippy::too_many_arguments)]
    pub fn decide_approval_with(
        &self,
        caller: &Caller,
        session: &SessionId,
        id: &ApprovalId,
        decision: DecisionInput,
        remember: Option<Remember>,
        reason: Option<String>,
        token: Option<UserActionToken>,
    ) -> Fut<'_, ()> {
        let (me, caller, id) = (self.0.clone(), caller.clone(), id.clone());
        let session = session.clone();
        Box::pin(async move {
            if let DecisionInput::Text(raw) = &decision {
                too_long("answer", harness_log::json_len(raw))?;
            }
            if reason.as_ref().is_some_and(|r| r.len() > REASON_IN_MAX) {
                return Err(HostError::InvalidInput("reason".into()));
            }
            let pending = {
                let st = lock(&me.state);
                match st.approvals.get(&session, &id) {
                    Some(p) => p.clone(),
                    None => {
                        let seen = st.decided.contains(&(session.clone(), id))
                            && st
                                .sessions
                                .get(&session)
                                .is_some_and(|s| caller.scope.sees(&s.app));
                        return Err(if seen {
                            HostError::AlreadyDecided
                        } else {
                            HostError::NotFound
                        });
                    }
                }
            };
            // The token is checked only for a pending approval the caller
            // may decide, so a refused call never spends one.
            may_answer(&caller.scope, &pending.owner).map_err(decide_error)?;
            let shown = match me.slot(&pending.session) {
                Some(slot) => shown(&slot, &pending.request),
                None => Target::Approval(id.clone()),
            };
            let verified = token
                .as_ref()
                .is_some_and(|t| me.deps.scopes.verify_action(&caller, t, &session, &shown));
            may_decide(&caller.scope, &pending.owner, token.as_ref(), verified)
                .map_err(decide_error)?;
            let slot = me.slot(&pending.session).ok_or(HostError::NotFound)?;
            let (decision, basis, answer) = interpret(&decision);
            // The person's own reason, for a denial they made.
            let reason = reason
                .filter(|_| decision == Decision::Deny && basis == Basis::User)
                .map(|r| one_line(&r, REASON_MAX))
                .filter(|r| !r.is_empty());
            let limit = pending.request.remember.clone().unwrap_or(Remember::Once);
            let remember = remember
                .map(|r| r.at_most(&limit))
                .filter(|r| verified && decision == Decision::Allow && r.rank() > 0);
            let d = ApprovalDecision {
                remember: remember.clone(),
                approval: id,
                decision,
                basis,
                by: caller.decider(),
                answer,
                reason,
            };
            let outs = me.apply(&slot, LoopInput::Decision(d)).await;
            // Another decision got there first, or the session failed:
            // this one was not taken, and its caller is told.
            not_taken(&outs, HostError::AlreadyDecided)?;
            // Remembered only once the loop took the decision.
            if let Some(how) = &remember {
                me.remember(&pending.session, &pending.owner, &pending.request, how);
            }
            Ok(())
        })
    }
}
