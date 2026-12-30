// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a memory tool call touches, resolved before policy judges it
//! (`docs/memory.md`): the shelf as a scope of kind `memory` (`saved`,
//! `notes` or `sessions`), the grant answer of
//! `harness_memory::policy::answer`, and the approval's preview items. A
//! change of the saved memories, and every forget, asks once outside
//! content is in the session; nothing is ever remembered.

use crate::recall::SessionMemory;
use harness_core::access::{Access, GrantAnswer, PreviewItem, Scope};
use harness_core::kits::memory::{NOTES, SAVED, SESSIONS, SESSION_SEARCH};
use harness_core::*;
use harness_memory::policy;
use harness_policy::memory::{WriteRequest, FORGET, SEARCH, WRITE};

/// Why a change asks once outside content is in the session.
const WHY: &str = "This conversation has read content from outside (a page or a file).";

/// The scope a call of `tool` acts on.
fn scope_of(tool: &str, input: &Value, write: Option<&WriteRequest>) -> Scope {
    let notes = match write {
        Some(w) => w.place.scope == MemoryScope::Agent,
        None => tool == SEARCH && input.get("scope").and_then(Value::as_str) == Some("agent"),
    };
    let (id, label) = match (tool, notes) {
        (SESSION_SEARCH, _) => (SESSIONS, "Earlier conversations"),
        (_, true) => (NOTES, "The assistant's notes"),
        _ => (SAVED, "Saved memories"),
    };
    Scope {
        kind: ScopeKind::Memory,
        id: id.into(),
        label: label.into(),
    }
}

/// The grant answer for a call of `tool` on `scope_id`, for a session of
/// `class` whose untrusted flag is `untrusted`.
pub(crate) fn answer(
    tool: &str,
    scope_id: &str,
    class: &SessionClass,
    untrusted: bool,
) -> GrantAnswer {
    let modifies = tool == WRITE || tool == FORGET;
    policy::answer(scope_id, modifies, &MemoryPolicy::Used, class, untrusted)
}

/// The preview items of a change: for a write its text, where it goes,
/// the person's words and why the person is asked; for a forget the id
/// only, so the approval adds no copy of the text to the log.
fn preview(
    tool: &str,
    input: &Value,
    write: Option<&WriteRequest>,
    asks: bool,
) -> Vec<PreviewItem> {
    let mut items = Vec::new();
    if let Some(w) = write {
        let place = match w.place.scope {
            MemoryScope::User => "about you, in every app",
            MemoryScope::Agent => "the assistant's own notes",
            _ => "for this app only",
        };
        items.push(PreviewItem::new("Text", &w.text));
        items.push(PreviewItem::new("Where", place));
        if let Some(q) = w
            .quote
            .as_deref()
            .filter(|_| w.place.scope != MemoryScope::Agent)
        {
            items.push(PreviewItem::new("Their words", q));
        }
    } else if tool == FORGET {
        let id = input.get("id").and_then(Value::as_str).unwrap_or("").trim();
        items.push(PreviewItem::new("Memory", id));
        items.push(PreviewItem::new("Note", "This cannot be undone."));
    }
    if asks && !items.is_empty() {
        items.push(PreviewItem::new("Why you are asked", WHY));
    }
    items
}

/// The access of a call: confined exactly when the answer allows it, so
/// no grant question remains; a forget cannot be undone; kept once.
pub(crate) fn access(
    tool: &str,
    input: &Value,
    write: Option<&WriteRequest>,
    memory: &SessionMemory,
    untrusted: bool,
) -> Access {
    let scope = scope_of(tool, input, write);
    let allow = answer(tool, &scope.id, &memory.class, untrusted) == GrantAnswer::Allow;
    Access {
        preview: preview(tool, input, write, !allow),
        scope,
        reversible: tool != FORGET,
        remember: Remember::Once,
        confined: allow,
        effects: None,
        also: Vec::new(),
        adds: Vec::new(),
        sensitive: false,
    }
}
