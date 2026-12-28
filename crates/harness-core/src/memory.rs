// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `memory` event: one per change a session makes to the memory store.
//! It holds a reference, never the text.

use crate::block::MemoryRef;
use crate::ids::Seq;
use crate::kinds::{MemoryOp, MemoryScope};
use serde::{Deserialize, Serialize};

/// A session created, revised or deleted a memory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryEvent {
    /// Created, revised or deleted.
    pub op: MemoryOp,
    /// The revision written; for a deletion, the revision that was current.
    #[serde(rename = "ref")]
    pub reference: MemoryRef,
    /// User, app or agent.
    pub scope: MemoryScope,
    /// The `user` event in this session whose words are the evidence. Absent
    /// for deletions and for agent notes, which are saved unreviewed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_seq: Option<Seq>,
}

/// The heading over the person's entries in a memory block.
pub const BLOCK_HEADING: &str =
    "What you remember about the person (from their own words; may be out of date):";
/// The heading over the agent's own notes in a memory block.
pub const NOTES_HEADING: &str = "Your own notes (not checked by the person):";

/// How the references of a context record are laid out as the block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryLayout {
    /// The first `entries` references are the person's entries.
    pub entries: u32,
    /// Entries the budget left out, named by the "more" line.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub more: u32,
    /// The next `notes` references are the agent's notes.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub notes: u32,
    /// The block's size in bytes when it was built, for token estimates.
    pub bytes: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The memory block of a session, by reference.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryBlock {
    /// Entries, then notes, in block order.
    pub refs: Vec<MemoryRef>,
    /// How they are laid out.
    pub layout: MemoryLayout,
}

/// The block as text, given what each reference stands for, in order
/// (entries, then notes). Every line ends in a line feed: the entries'
/// heading and one `- <text>` line each, the notes' heading and lines,
/// then the "more" line, which names `memory_search` when `search` (the
/// tool is in the session's list). Empty when nothing is placed.
pub fn block_text(layout: &MemoryLayout, shown: &[&str], search: bool) -> String {
    let entries = (layout.entries as usize).min(shown.len());
    let notes = (layout.notes as usize).min(shown.len() - entries);
    let mut out = String::new();
    let lines = |out: &mut String, heading: &str, texts: &[&str]| {
        if texts.is_empty() {
            return;
        }
        out.push_str(heading);
        out.push('\n');
        for t in texts {
            out.push_str("- ");
            out.push_str(t);
            out.push('\n');
        }
    };
    lines(&mut out, BLOCK_HEADING, &shown[..entries]);
    lines(&mut out, NOTES_HEADING, &shown[entries..entries + notes]);
    if layout.more > 0 && !out.is_empty() {
        out.push_str(&more_line(layout.more, search));
        out.push('\n');
    }
    out
}

/// `(N more: memory_search finds them)`, or `(N more)` without the tool.
pub fn more_line(more: u32, search: bool) -> String {
    match search {
        true => format!("({more} more: memory_search finds them)"),
        false => format!("({more} more)"),
    }
}

/// Whether the result of `tool` with this `meta` brought untrusted text
/// into the session: a memory or session search result whose meta has
/// `"untrusted": true`. The tools declare only that they read private
/// data.
pub fn untrusted_result(tool: &str, meta: Option<&crate::Value>) -> bool {
    matches!(tool, "memory_search" | "session_search")
        && matches!(
            meta.and_then(|m| m.get("untrusted")),
            Some(crate::Value::Bool(true))
        )
}

/// What a memory reference stands for when a request is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    /// The revision's text.
    Text(String),
    /// The memory, or this revision, is gone.
    Deleted,
    /// Memory may not reach this request.
    Withheld,
}

/// What the model reads in place of a deleted memory.
pub const DELETED: &str = "[memory deleted]";
/// What the model reads in place of a withheld memory.
pub const WITHHELD: &str = "[memory withheld]";

impl Resolved {
    /// The text the model reads.
    pub fn shown(&self) -> &str {
        match self {
            Resolved::Text(t) => t,
            Resolved::Deleted => DELETED,
            Resolved::Withheld => WITHHELD,
        }
    }
}
