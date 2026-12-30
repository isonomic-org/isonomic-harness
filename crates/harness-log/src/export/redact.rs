// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A log for export with the text of forgotten memories left out. The
//! `memory` event after a `memory_write` result names the revision the
//! call wrote; when the store no longer keeps that revision (the memory
//! was forgotten, or the revision is older than those kept), the call's
//! `text` and `quote`, and the approval summary and all preview values, read
//! [`MEMORY_DELETED`] in the exported copy. A call answered
//! [`KEPT_AS`] wrote no event; its text is left out when the store no
//! longer keeps the matching text.

use crate::recall::MEMORY_DELETED;
use harness_core::*;
use std::collections::{BTreeMap, BTreeSet};

/// The tool whose input holds a memory's text.
const WRITE: &str = "memory_write";
/// The input fields that hold it.
const FIELDS: [&str; 2] = ["text", "quote"];

/// How a `memory_write` result that wrote nothing, because the text is
/// already kept, begins; the memory's id and a full stop follow.
pub const KEPT_AS: &str = "Already kept as ";

/// The memory a result answered [`KEPT_AS`] names.
pub fn kept_as(result: &ToolResult) -> Option<MemoryId> {
    if result.outcome != ToolOutcome::Ok {
        return None;
    }
    result.content.iter().find_map(|b| match b {
        Block::Text { text } => {
            let id = text.strip_prefix(KEPT_AS)?.strip_suffix('.')?;
            Some(MemoryId::new(id))
        }
        _ => None,
    })
}

/// The memory each `memory_write` call of `events` answered [`KEPT_AS`]
/// named, by call.
pub fn kept(events: &[SessionEvent]) -> BTreeMap<CallId, MemoryId> {
    let mut writes = BTreeSet::new();
    let mut out = BTreeMap::new();
    for e in events {
        match &e.event {
            Event::ToolCall(c) if c.tool == WRITE => {
                writes.insert(c.call.clone());
            }
            Event::ToolResult(r) if writes.contains(&r.call) => {
                if let Some(id) = kept_as(r) {
                    out.insert(r.call.clone(), id);
                }
            }
            _ => {}
        }
    }
    out
}

/// The revision each `memory_write` call of `events` wrote, by call.
pub fn written(events: &[SessionEvent]) -> BTreeMap<CallId, MemoryRef> {
    let mut writes = BTreeSet::new();
    let mut open: Option<CallId> = None;
    let mut out = BTreeMap::new();
    for e in events {
        match &e.event {
            Event::ToolCall(c) if c.tool == WRITE => {
                writes.insert(c.call.clone());
            }
            Event::ToolResult(r) => {
                open = writes.contains(&r.call).then(|| r.call.clone());
            }
            Event::Memory(m) if m.op != MemoryOp::Deleted => {
                if let Some(call) = open.take() {
                    out.insert(call, m.reference.clone());
                }
            }
            _ => {}
        }
    }
    out
}

/// `events` with the text of each `memory_write` left out whose revision
/// `gone` names, or that was answered [`KEPT_AS`] a memory `forgotten`
/// names.
pub fn without_forgotten(
    events: &[SessionEvent],
    gone: &[MemoryRef],
    forgotten: &[MemoryId],
) -> Vec<SessionEvent> {
    let wrote = written(events)
        .into_iter()
        .filter(|(_, r)| gone.contains(r));
    let named = kept(events)
        .into_iter()
        .filter(|(_, id)| forgotten.contains(id));
    let calls: BTreeSet<CallId> = wrote.map(|(c, _)| c).chain(named.map(|(c, _)| c)).collect();
    without_write_text(events, &calls)
}

/// Replace the arguments and approval text for the selected memory writes.
/// Different writes naming one memory can refer to different revisions.
pub fn without_write_text(events: &[SessionEvent], calls: &BTreeSet<CallId>) -> Vec<SessionEvent> {
    let mut out = events.to_vec();
    for e in &mut out {
        match &mut e.event {
            Event::ToolCall(c) if calls.contains(&c.call) => {
                if let Value::Object(map) = &mut c.input {
                    for field in FIELDS {
                        if let Some(Value::String(s)) = map.get_mut(field) {
                            *s = MEMORY_DELETED.to_owned();
                        }
                    }
                }
                c.input_raw = c.input_raw.as_ref().map(|_| MEMORY_DELETED.to_owned());
            }
            Event::ApprovalRequest(a) if a.call.as_ref().is_some_and(|id| calls.contains(id)) => {
                // The card can normalize whitespace and its summary can contain
                // escaped or truncated JSON. Neither is a copy of the raw input.
                a.summary = MEMORY_DELETED.to_owned();
                for item in &mut a.preview {
                    item.value = MEMORY_DELETED.to_owned();
                }
            }
            _ => {}
        }
    }
    out
}
