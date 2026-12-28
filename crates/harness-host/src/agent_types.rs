// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The host's types for helpers, changed files, rewind and the attention
//! feed (`docs/host-api-agents.md`).

use harness_core::*;

/// One helper step, on the parent's stream (not logged): counts and the
/// title only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildProgress {
    /// The helper's session.
    pub child: SessionId,
    /// The parent's `delegate_task` call.
    pub call: CallId,
    /// The helper's title.
    pub title: String,
    /// Model steps it took so far.
    pub steps: u64,
    /// Tokens it used so far, in and out.
    pub tokens: u64,
    /// Since it started.
    pub elapsed_ms: u64,
}

/// What a turn did to one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    /// The turn made it.
    Created,
    /// The turn changed it.
    Edited,
    /// The turn moved it.
    Moved,
    /// The turn moved it to the Trash.
    Deleted,
}

/// One file a turn changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnChange {
    /// Its logical path now.
    pub path: String,
    /// What became of it.
    pub kind: ChangeKind,
    /// Lines added, summed over the calls.
    pub added: u32,
    /// Lines removed, summed over the calls.
    pub removed: u32,
    /// The last call that changed it.
    pub call: CallId,
}

/// The files a turn changed and the commands it ran.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnChanges {
    /// By path, at most 200.
    pub changes: Vec<TurnChange>,
    /// Entries past 200.
    pub more: u32,
    /// Commands the turn ran.
    pub commands: u32,
}

/// Why a rewind left a change as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptWhy {
    /// The file changed since ("changed since").
    ChangedSince,
    /// What was kept for it is gone ("no longer there").
    NoLongerThere,
    /// The rewind takes back the conversation only ("not requested").
    NotRequested,
}

/// A change a rewind left as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptChange {
    /// The call that made it.
    pub call: CallId,
    /// Its logical path.
    pub path: String,
    /// Why.
    pub why: KeptWhy,
}

/// What a rewind did, or would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewindReport {
    /// The rewind's id; `None` from a preview.
    pub rewind: Option<String>,
    /// The session that goes on: the fork, or the same session for
    /// `files`.
    pub session: SessionId,
    /// The calls whose changes were undone, in the order undone.
    pub undone: Vec<CallId>,
    /// The changes left as they are.
    pub kept: Vec<KeptChange>,
    /// Calls after the boundary that cannot be undone.
    pub not_reversible: u32,
    /// Background processes stopped.
    pub stopped: u32,
}

/// What a session needs from the person, or that it no longer does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttentionKind {
    /// Its turn finished.
    Done,
    /// Its turn failed.
    Failed,
    /// Its turn reached a limit.
    Limit,
    /// It waits for an approval.
    NeedsApproval,
    /// It waits for an answer.
    NeedsAnswer,
    /// A helper of it finished while its turn went on.
    ChildDone,
    /// What was waiting is settled.
    Cleared,
}

/// One item of the attention feed: metadata only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttentionItem {
    /// The session.
    pub session: SessionId,
    /// Its title.
    pub title: Option<String>,
    /// What it needs.
    pub kind: AttentionKind,
    /// When.
    pub at: Millis,
}
