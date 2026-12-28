// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! "Allow for this session": what a person's answer covers.
//!
//! An answer for the session covers the same tool, acting the same way on
//! the same folder or site, in that session only: what the person saw when
//! they answered. Another tool on the same place asks again. The grants
//! keep the answer for the act and the place, so revoking the grant ends
//! it; the host keeps which tool it was for, and allows a call only when
//! both hold it. An answer for always is a standing grant, as before.

use crate::exec::lock;
use crate::host::Inner;
use harness_core::access::Scope;
use harness_core::*;

/// One session answer: the session, the tool, the act and the place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SessionAllow {
    pub(crate) session: SessionId,
    pub(crate) tool: String,
    pub(crate) effect: Effect,
    pub(crate) kind: ScopeKind,
    pub(crate) place: String,
}

impl SessionAllow {
    pub(crate) fn new(session: &SessionId, tool: &str, effect: &Effect, scope: &Scope) -> Self {
        Self {
            session: session.clone(),
            tool: tool.to_owned(),
            effect: effect.clone(),
            kind: scope.kind.clone(),
            place: scope.id.clone(),
        }
    }
}

impl Inner {
    /// Whether the person allowed this tool's act on this place for the
    /// session.
    pub(crate) fn allowed_for_session(&self, allow: &SessionAllow) -> bool {
        lock(&self.state).session_allows.contains(allow)
    }

    /// Drop the session's answers for this act on this place, whatever the
    /// tool: the grants no longer hold them.
    pub(crate) fn forget_for_session(&self, allow: &SessionAllow) {
        lock(&self.state).session_allows.retain(|a| {
            !(a.session == allow.session
                && a.effect == allow.effect
                && a.kind == allow.kind
                && a.place == allow.place)
        });
    }

    /// Keep a session answer.
    pub(crate) fn allow_for_session(&self, allow: SessionAllow) {
        let mut st = lock(&self.state);
        if !st.session_allows.contains(&allow) {
            st.session_allows.push(allow);
        }
    }
}

/// A call's `tool.call` record, the latest first.
fn call_record<'a>(
    events: &'a [SessionEvent],
    call: &CallId,
) -> Option<(&'a SessionEvent, &'a ToolCall)> {
    events.iter().rev().find_map(|e| match &e.event {
        Event::ToolCall(c) if &c.call == call => Some((e, c)),
        _ => None,
    })
}

/// The tool a call of the session was made to, from its `tool.call`.
pub(crate) fn tool_of(events: &[SessionEvent], call: &CallId) -> Option<String> {
    call_record(events, call).map(|(_, c)| c.tool.clone())
}

/// The turn a call of the session was made in, from its `tool.call`.
pub(crate) fn turn_of(events: &[SessionEvent], call: &CallId) -> Option<TurnId> {
    call_record(events, call).and_then(|(e, _)| e.turn.clone())
}

/// The model of the step a call of the session was made in, from that
/// step's `step.start`.
pub(crate) fn model_of(events: &[SessionEvent], call: &CallId) -> Option<String> {
    let step = call_record(events, call)?.0.step.clone()?;
    events.iter().find_map(|e| match &e.event {
        Event::StepStart(s) if e.step.as_ref() == Some(&step) => Some(s.model.clone()),
        _ => None,
    })
}

/// Whether a person allowed `call` itself: an approval for it was
/// decided allow by a person (not by policy, a timeout or a cancel).
pub(crate) fn approved(events: &[SessionEvent], call: &CallId) -> bool {
    let asked = |a: &ApprovalId| {
        events.iter().any(|e| {
            matches!(&e.event, Event::ApprovalRequest(r)
                if &r.approval == a && r.call.as_ref() == Some(call))
        })
    };
    events.iter().any(|e| match &e.event {
        Event::ApprovalDecision(d) => {
            d.decision == Decision::Allow && d.basis == Basis::User && asked(&d.approval)
        }
        _ => false,
    })
}
