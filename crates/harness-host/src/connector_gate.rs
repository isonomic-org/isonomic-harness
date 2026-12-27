// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The connector gate (`docs/tools.md`): one link per session that asks
//! the person first about a `connection_act` call whose connection is not
//! a reviewed connector or is not in this turn's view of the connections.
//! A call made through `find_tool` reaches the gate as the call it
//! forwards. Policy's own verdict still stands when it asks already.
//!
//! While a step's model reply comes, the host has the kit take the turn's
//! view when the session may call `connection_act`, so the gate judges a
//! call on this turn's connections even when the turn lists none.

use crate::exec::lock;
use crate::host::{Inner, Slot};
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_loop::{Interceptor, Link, Session, StepInfo};
use harness_toolkit::ConnectorsKit;
use std::sync::Arc;

/// The tool the gate looks at.
const ACT: &str = "connection_act";

struct Gate {
    kit: Arc<dyn harness_tools::Kit>,
    session: SessionId,
    /// The turn the session's steps run in.
    turn: Option<TurnId>,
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

    /// The fetch of the turn's view of the connections for `step`, when
    /// the session may call `connection_act`.
    pub(crate) fn connections_for(
        &self,
        slot: &Slot,
        step: &StepId,
    ) -> Option<BoxFuture<'static, ()>> {
        lock(&slot.registry).get(ACT)?;
        let kit = self
            .connectors()?
            .as_any()?
            .downcast_ref::<ConnectorsKit>()?;
        let turn = lock(&slot.lp)
            .events()
            .iter()
            .rev()
            .find_map(|e| match &e.step {
                Some(s) if s == step => e.turn.clone(),
                _ => None,
            })?;
        Some(kit.prime(slot.app.clone(), slot.id.clone(), turn))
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
