// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The connector gate (`docs/tools.md`): one link per session that asks
//! the person first about a `connection_act` call, direct or through
//! `find_tool`, whose connection is not a reviewed connector or is not in
//! the session's latest listing. Policy's own verdict still stands when
//! it asks already.

use crate::host::Inner;
use harness_core::kits::runtime::FIND_TOOL;
use harness_core::*;
use harness_loop::{Interceptor, Link, Session};
use harness_toolkit::ConnectorsKit;
use std::sync::Arc;

/// The tool the gate looks at.
const ACT: &str = "connection_act";

struct Gate {
    kit: Arc<dyn harness_tools::Kit>,
    session: SessionId,
}

/// The connection a call of `connection_act` names, direct or forwarded.
fn handle_of(call: &ToolCall) -> Option<String> {
    let input = match call.tool.as_str() {
        ACT => call.input.clone(),
        FIND_TOOL if call.input.get("use").and_then(Value::as_str) == Some(ACT) => {
            let text = call.input.get("input").and_then(Value::as_str)?;
            Value::parse_json(text)?
        }
        _ => return None,
    };
    input
        .get("connection")
        .and_then(Value::as_str)
        .map(String::from)
}

impl Interceptor for Gate {
    fn pre_tool(&mut self, call: &ToolCall) -> Link {
        let Some(handle) = handle_of(call) else {
            return Link::Pass;
        };
        let kit = self
            .kit
            .as_any()
            .and_then(|a| a.downcast_ref::<ConnectorsKit>());
        match kit.and_then(|k| k.known(&self.session, &handle)) {
            Some((_, true)) => Link::Pass,
            Some((label, false)) => Link::Ask(format!("{label} is not a reviewed connector.")),
            None => Link::Ask(format!("{handle} is not a reviewed connector.")),
        }
    }
}

impl Inner {
    /// `lp` with the connector gate, when the host has the connectors kit.
    pub(crate) fn gated(&self, mut lp: Session, session: &SessionId) -> Session {
        let kit = self.kits.iter().find(|k| {
            let any = k.as_any();
            any.is_some_and(|a| a.downcast_ref::<ConnectorsKit>().is_some())
        });
        if let Some(kit) = kit {
            lp.add_link(Box::new(Gate {
                kit: kit.clone(),
                session: session.clone(),
            }));
        }
        lp
    }
}
