// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a person's act answers besides approvals and questions: an ask
//! call's answer, and an action on a shown component. Both need a
//! user-action token bound to the call (`docs/host-api.md`).
//!
//! An ask answer that carries values is the person's; one that asserts
//! nothing for them (`{"answered": false, ...}`, or an error such as
//! `ask.unreadable`) needs no token. A component action is a new user
//! turn whose content holds one `json` block, `{component, call, action,
//! values}`, beside the sentence the person would have typed. It is
//! taken only for a display call that was shown, whose spec lists that
//! action, with values its schema accepts, and only once per call: the
//! component is frozen after it.

use crate::exec::lock;
use crate::host::Slot;
use crate::types::*;
use harness_core::*;
use std::sync::Arc;

/// What the log shows of a call, read once: its kind, whether it is an
/// ask call, and whether it is open (a client call with no result yet).
pub(crate) struct Logged {
    pub(crate) kind: Option<ToolKind>,
    pub(crate) ask: bool,
    pub(crate) open: bool,
}

/// What the log shows of `call` now. One read answers all three, so a
/// call recorded in between cannot be seen as open and as not an ask.
pub(crate) fn logged(slot: &Slot, call: &CallId) -> Logged {
    let lp = lock(&slot.lp);
    let mut seen = Logged {
        kind: None,
        ask: false,
        open: false,
    };
    for e in lp.events() {
        match &e.event {
            Event::ToolCall(c) if &c.call == call => {
                seen.kind = Some(c.kind.clone());
                seen.open = c.kind == ToolKind::Client;
                seen.ask = seen.open && ask::ask_spec(&c.tool).is_some();
            }
            Event::ToolResult(r) if &r.call == call => seen.open = false,
            _ => {}
        }
    }
    seen
}

/// Whether `result`, given to an ask call, speaks for the person: an ok
/// result unless every block of it is `{"answered": false, ...}` with no
/// values.
pub(crate) fn carries_values(result: &ClientOutcome) -> bool {
    let ClientOutcome::Ok(blocks) = result else {
        return false;
    };
    blocks.is_empty() || !blocks.iter().all(unanswered)
}

/// `{"answered": false, ...}` with no `values`, as text or as data.
fn unanswered(b: &Block) -> bool {
    let value = match b {
        Block::Text { text } => serde_json::from_str::<Value>(text).ok(),
        Block::Json { value } => Some(value.clone()),
        _ => None,
    };
    value.is_some_and(|v| {
        v.get("answered") == Some(&Value::Bool(false)) && v.get("values").is_none()
    })
}

/// Whether `call` of the session is open for a person's answer: recorded
/// to a client tool, with no result yet.
pub(crate) fn answerable(slot: &Arc<Slot>, call: &CallId) -> bool {
    let lp = lock(&slot.lp);
    let mut found = false;
    for e in lp.events() {
        match &e.event {
            Event::ToolCall(c) if &c.call == call => found = c.kind == ToolKind::Client,
            Event::ToolResult(r) if &r.call == call => return false,
            _ => {}
        }
    }
    found
}

/// Whether `call` of the session is a shown component that may still take
/// an action: a display call shown, whose spec lists actions, with no
/// action sent for it yet.
pub(crate) fn actionable(slot: &Arc<Slot>, call: &CallId) -> bool {
    let lp = lock(&slot.lp);
    let mut tool = None;
    let mut shown = false;
    for e in lp.events() {
        match &e.event {
            Event::ToolCall(c) if &c.call == call && c.kind == ToolKind::Display => {
                tool = Some(c.tool.clone());
            }
            Event::ToolResult(r) if &r.call == call => {
                shown = r.display == Some(DisplayOutcome::Shown);
            }
            Event::User(u) if u.content.iter().any(|b| acts_on(b, call)) => return false,
            _ => {}
        }
    }
    let lists = tool
        .and_then(|t| display::display_spec(&t))
        .is_some_and(|s| !s.actions.is_empty());
    shown && lists
}

fn acts_on(b: &Block, call: &CallId) -> bool {
    matches!(action_of(b), Some(Ok(a)) if &a.call == call)
}

/// A component action, as sent.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Action {
    pub(crate) component: String,
    pub(crate) call: CallId,
    pub(crate) action: String,
    pub(crate) values: Value,
}

/// The component action a block holds: `None` for a block that is not
/// one (no `action` key), an error for one that is malformed.
pub(crate) fn action_of(b: &Block) -> Option<Result<Action, String>> {
    let Block::Json { value } = b else {
        return None;
    };
    value.get("action")?;
    let text = |k: &str| value.get(k).and_then(Value::as_str).map(str::to_owned);
    let known = ["component", "call", "action", "values"];
    let Value::Object(fields) = value else {
        return Some(Err("A component action is an object.".into()));
    };
    if let Some(k) = fields.keys().find(|k| !known.contains(&k.as_str())) {
        return Some(Err(format!("A component action has no field \"{k}\".")));
    }
    let (Some(component), Some(call), Some(action)) =
        (text("component"), text("call"), text("action"))
    else {
        return Some(Err(
            "A component action names its component, call and action.".into(),
        ));
    };
    let values = value
        .get("values")
        .cloned()
        .unwrap_or_else(|| Value::object::<String>([]));
    Some(Ok(Action {
        component,
        call: CallId::from(call.as_str()),
        action,
        values,
    }))
}

/// The one component action of a message, checked against the session's
/// log: `Ok(None)` when the message holds none.
pub(crate) fn check_action(
    slot: &Arc<Slot>,
    content: &[Block],
) -> Result<Option<Action>, HostError> {
    let mut found = content.iter().filter_map(action_of);
    let Some(first) = found.next() else {
        return Ok(None);
    };
    if found.next().is_some() {
        return Err(HostError::InvalidInput(
            "A message holds at most one component action.".into(),
        ));
    }
    let a = first.map_err(HostError::InvalidInput)?;
    let shown = lock(&slot.lp).events().iter().find_map(|e| match &e.event {
        Event::ToolCall(c) if c.call == a.call && c.kind == ToolKind::Display => {
            Some((c.tool.clone(), c.input.clone()))
        }
        _ => None,
    });
    let Some((_, input)) = shown.filter(|(tool, _)| *tool == a.component) else {
        return Err(HostError::InvalidInput(format!(
            "No {} was shown as {} in this session.",
            a.component, a.call
        )));
    };
    display::validate_action(&a.component, &a.action, &a.values, &input)
        .map_err(|e| HostError::InvalidInput(e.reason))?;
    Ok(Some(a))
}
