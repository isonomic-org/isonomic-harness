// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The types of the person's memory page, of searching earlier
//! conversations, of exporting one and of sending with skills.

use crate::types::SessionSummary;
use harness_core::search::Speaker;
use harness_core::*;

/// What [`crate::Host::memories_list`] lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryFilter {
    /// One shelf; every shelf the caller reaches when `None`.
    pub scope: Option<MemoryScope>,
    /// For the shell: whose app and agent shelves.
    pub app: Option<AppId>,
    /// Rows that hold every folded word.
    pub text: Option<String>,
    /// From the previous page: `<updated>:<id>` of its last row.
    pub cursor: Option<String>,
    /// 0 means 50; at most 100.
    pub limit: u32,
}

/// One memory as the person's page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryRow {
    /// Its id.
    pub id: MemoryId,
    /// Its shelf.
    pub scope: MemoryScope,
    /// The app whose shelf it is on; empty for the user's shelf.
    pub app: AppId,
    /// For a note: the agent (preset) that keeps it.
    pub preset: Option<PresetId>,
    /// Its text.
    pub text: String,
    /// Its current revision.
    pub revision: u32,
    /// When its first revision was written.
    pub created: Millis,
    /// When its current revision was written.
    pub updated: Millis,
    /// When a block or a search last showed it.
    pub used: Millis,
    /// Pinned to the top of the block.
    pub pinned: bool,
    /// The session that wrote it, for a model's write.
    pub session: Option<SessionId>,
    /// The person's message that holds its quote.
    pub evidence_seq: Option<Seq>,
    /// Written after the session read outside content.
    pub tainted: bool,
}

/// One earlier conversation that holds the words searched for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionFound {
    /// The session.
    pub summary: SessionSummary,
    /// The message the passage is from.
    pub seq: Seq,
    /// Who wrote it.
    pub speaker: Speaker,
    /// The passage around the words.
    pub passage: String,
}

/// How [`crate::Host::export_session`] writes a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    /// The conversation as Markdown.
    Markdown,
    /// The conversation and its tool results as Markdown.
    MarkdownWithTools,
    /// The log itself, one event per line.
    Log,
}

/// An exported session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    /// `text/markdown` or `application/jsonl`.
    pub media_type: &'static str,
    /// The export.
    pub text: String,
    /// Its delegated tasks, which are exported one by one.
    pub children: Vec<SessionId>,
}

/// What [`crate::Host::send_with`] sends beside the input.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct SendOptions {
    /// Skill names in selection order. Repeats count once, up to two distinct names.
    pub skills: Vec<String>,
}

impl SendOptions {
    /// Options that attach `skills`.
    pub fn skills(skills: Vec<String>) -> Self {
        Self { skills }
    }
}
