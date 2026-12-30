// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Memory in the loop: the turn's context record with the memory the host
//! placed for it, the policy every request of the session then records,
//! the `memory` events after a change, and the ask before a change once
//! untrusted content is in the session.
//!
//! The host places the memory (it reads the store); the loop records it
//! as references, never text. A turn whose context holds memory sets the
//! session's private flag. The policy recorded on the latest context
//! record is copied onto each reply's `step.start`; a summary step
//! withholds memory, so no summary ever holds a memory's text.

use crate::context::context_text;
use crate::machine::Session;
use crate::*;
use harness_core::memory::MemoryLayout;
use harness_policy::memory::{asks_for, changes, precheck};
use harness_policy::Verdict;
use harness_tools::ToolDone;

/// The memory the host placed in a turn's context: the revisions, in the
/// order they go to the model, and whether memory is used for the turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    /// The revisions.
    pub refs: Vec<MemoryRef>,
    /// Used, withheld or off.
    pub policy: MemoryPolicy,
    /// How many memories the session reads did not fit the budget.
    pub more: usize,
    /// How the references are laid out as the block; `None` for the
    /// earlier framed list, whose "more" goes in the record's text.
    pub layout: Option<MemoryLayout>,
    /// The person changed a placed entry: the record says so before the
    /// block.
    pub changed: bool,
}

/// The line before a block the person changed.
pub const CHANGED_LINE: &str = "The person changed what you remember. It now reads:";

/// The line a context record carries when memories did not fit the
/// block: how many, and that a search finds them when the session may
/// search.
pub fn more_line(more: usize, search: bool) -> String {
    let n = match more {
        1 => "1 more saved memory is".to_owned(),
        n => format!("{n} more saved memories are"),
    };
    match search {
        true => format!("{n} not shown here; memory_search finds them."),
        false => format!("{n} not shown here."),
    }
}

impl Session {
    /// The turn's context record: the context link's text, and the memory
    /// the host placed. Nothing when both are empty and memory has no
    /// policy for the session.
    pub(crate) fn emit_context(
        &mut self,
        mut context: Option<RequestContext>,
        memory: Option<Placed>,
    ) {
        if let Some(c) = context.as_mut() {
            let keep = self.cfg.preset.compaction.keep_turns;
            let now = self.turn.as_ref().map(|t| &t.id);
            crate::screen::settle(c, &self.events, now, keep, self.compact_mark);
        }
        let linked = context
            .as_ref()
            .and_then(|c| context_text(&self.cfg.preset.context, c));
        let (mut text, mut kept) = match linked {
            Some((text, kept)) => (text, Some(kept)),
            None => (
                String::new(),
                context.as_ref().and_then(crate::screen::kept),
            ),
        };
        // The screen part follows the link's line, or stands alone.
        if let Some(part) = context.as_ref().and_then(crate::screen::text) {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(part);
        }
        if let Some(k) = kept.as_mut() {
            crate::screen::blank(k);
        }
        // A session no one can be asked in says so after the date. Only
        // sessions whose start records the revision-4 fields: a log written
        // before them is written again as it was.
        let unattended = self.cfg.preset.class != SessionClass::Interactive;
        if unattended && self.cfg.outside_frame && !text.is_empty() {
            text = crate::context::with_unattended_line(&text);
        }
        let (refs, policy, layout) = match memory {
            Some(m) if m.policy == MemoryPolicy::Used && m.layout.is_some() => {
                if m.changed && !m.refs.is_empty() {
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(CHANGED_LINE);
                }
                let layout = m.layout.filter(|_| !m.refs.is_empty());
                (m.refs, Some(m.policy), layout)
            }
            Some(m) if m.policy == MemoryPolicy::Used => {
                if m.more > 0 {
                    let search = self.cfg.memory.as_ref().is_some_and(|a| {
                        a.tools.iter().any(|t| t == harness_policy::memory::SEARCH)
                    });
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(&more_line(m.more, search));
                }
                (m.refs, Some(m.policy), None)
            }
            Some(m) => (Vec::new(), Some(m.policy), None),
            None => (Vec::new(), None, None),
        };
        let (parts, entries) = match self.notes.take() {
            Some(now) => crate::notes::sections(&self.events, &now),
            None => (Vec::new(), Vec::new()),
        };
        for part in parts {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str(&part);
        }
        let kept = match (kept, entries.is_empty()) {
            (kept, true) => kept,
            (kept, false) => Some(RequestContext {
                instructions: entries,
                ..kept.unwrap_or_default()
            }),
        };
        if text.is_empty() && refs.is_empty() && policy.is_none() && kept.is_none() {
            return;
        }
        if !refs.is_empty() {
            self.flags.private = true;
        }
        self.emit(
            None,
            Event::System(System {
                untrusted: false,
                memory_layout: layout,
                origin: SystemOrigin::Context,
                memory: refs,
                memory_policy: policy,
                text,
                context: kept,
            }),
        );
    }

    /// The session's memory policy: the latest context record's.
    pub(crate) fn memory_policy(&self) -> Option<MemoryPolicy> {
        self.events.iter().rev().find_map(|e| match &e.event {
            Event::System(s) if s.origin == SystemOrigin::Context => s.memory_policy.clone(),
            _ => None,
        })
    }

    /// The policy a summary step records: memory withheld, when the
    /// session has a policy at all.
    pub(crate) fn summary_memory_policy(&self) -> Option<MemoryPolicy> {
        self.memory_policy().map(|_| MemoryPolicy::Withheld)
    }

    /// For a call that changes memory: the rules up to the ask, then the
    /// ask once untrusted content is in the session. `None` for any other
    /// call, or when the session has no memory: policy judges it as usual.
    /// A refusal is the call's failed result, naming the reason and never
    /// the value.
    pub(crate) fn memory_verdict(
        &self,
        spec: &ToolSpec,
        rec: &ToolCall,
    ) -> Option<Result<Verdict, ToolDone>> {
        if spec.kind != ToolKind::Engine || !changes(&spec.name) {
            return None;
        }
        let access = self.cfg.memory.as_ref()?;
        let change = match precheck(&spec.name, &rec.input, access, &self.id, &self.events) {
            Ok(c) => c,
            Err(r) => return Some(Err(ToolDone::error(r.code, &r.message))),
        };
        asks_for(&self.flags, &change).then_some(Ok(Verdict::Ask(ApprovalRule::ThreeFlag)))
    }

    /// The `memory` events of an ok result, right after it.
    pub(crate) fn emit_memory(&mut self, step: &StepId, changes: Vec<MemoryEvent>) {
        for m in changes {
            self.emit(Some(step.clone()), Event::Memory(m));
        }
    }
}
