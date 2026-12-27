// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The connector gate (`docs/tools.md`): one link per session that asks
//! the person first about a `connection_act` call whose connection is not
//! a reviewed connector or is not in this turn's view of the connections.
//! A call made through `find_tool` reaches the gate as the call it
//! forwards. Policy's own verdict still stands when it asks already.
//!
//! When a step's reply makes its first call of `connection_act`, directly
//! or through `find_tool`, the host has the kit take the turn's view
//! before the loop reads that call, so the gate judges it on this turn's
//! connections even when the turn lists none. The fetch is bounded by the
//! connections' deadline; when it fails or runs out, the view holds
//! nothing and the gate asks. A reply that calls no connector fetches
//! nothing.

use crate::exec::lock;
use crate::host::{Inner, Slot};
use harness_core::*;
use harness_log::ModelEvent;
use harness_loop::{Interceptor, Link, Session, StepInfo};
use harness_toolkit::ConnectorsKit;
use harness_tools::deadline::CONNECTION_MS;
use std::sync::Arc;

/// The tool the gate looks at.
const ACT: &str = "connection_act";

struct Gate {
    kit: Arc<dyn harness_tools::Kit>,
    session: SessionId,
    /// The turn the session's steps run in.
    turn: Option<TurnId>,
}

/// The tool a `find_tool` call forwards to.
const FIND: &str = "find_tool";

/// Whether `event` is a call of `connection_act`, made directly or
/// forwarded by `find_tool`.
pub(crate) fn calls_act(event: &ModelEvent) -> bool {
    let ModelEvent::ToolCall { tool, input } = event else {
        return false;
    };
    tool == ACT
        || tool == FIND
            && Value::parse_json(input.trim())
                .is_some_and(|v| v.get("use").and_then(Value::as_str) == Some(ACT))
}

/// The connection a call of `connection_act` names.
fn handle_of(call: &ToolCall) -> Option<&str> {
    if call.tool != ACT {
        return None;
    }
    call.input.get("connection").and_then(Value::as_str)
}

impl Interceptor for Gate {
    fn pre_step(&mut self, step: &StepInfo) -> Link {
        self.turn = Some(step.turn.clone());
        Link::Pass
    }

    fn pre_tool(&mut self, call: &ToolCall) -> Link {
        let Some(handle) = handle_of(call) else {
            return Link::Pass;
        };
        let kit = self
            .kit
            .as_any()
            .and_then(|a| a.downcast_ref::<ConnectorsKit>());
        let turn = self.turn.as_ref();
        let known = kit
            .zip(turn)
            .and_then(|(k, t)| k.known(&self.session, t, handle));
        match known {
            Some((_, true)) => Link::Pass,
            Some((label, false)) => Link::Ask(format!("{label} is not a reviewed connector.")),
            None => Link::Ask(format!("{handle} is not a reviewed connector.")),
        }
    }
}

impl Inner {
    /// The host's connectors kit, if it has one.
    fn connectors(&self) -> Option<&Arc<dyn harness_tools::Kit>> {
        self.kits.iter().find(|k| {
            let any = k.as_any();
            any.is_some_and(|a| a.downcast_ref::<ConnectorsKit>().is_some())
        })
    }

    /// Take the turn's view of the connections for `step`, when the
    /// session may call `connection_act`: done, failed or past the
    /// connections' deadline, the step goes on.
    pub(crate) async fn take_connections(&self, slot: &Slot, step: &StepId) {
        let fetch = {
            let Some(kit) = self.connectors().and_then(|k| k.as_any()) else {
                return;
            };
            let Some(kit) = kit.downcast_ref::<ConnectorsKit>() else {
                return;
            };
            if lock(&slot.registry).get(ACT).is_none() {
                return;
            }
            let turn = lock(&slot.lp)
                .events()
                .iter()
                .rev()
                .find_map(|e| match &e.step {
                    Some(s) if s == step => e.turn.clone(),
                    _ => None,
                });
            let Some(turn) = turn else { return };
            kit.prime(slot.app.clone(), slot.id.clone(), turn)
        };
        self.within(CONNECTION_MS, fetch).await;
    }

    /// `lp` with the connector gate, when the host has the connectors kit.
    pub(crate) fn gated(&self, mut lp: Session, session: &SessionId) -> Session {
        if let Some(kit) = self.connectors() {
            lp.add_link(Box::new(Gate {
                kit: kit.clone(),
                session: session.clone(),
                turn: None,
            }));
        }
        lp
    }
}
