// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The live channel: token deltas while a reply streams, and the output
//! of a running command. Not stored, lossy, separate from durable events.
//! The durable `assistant` or `tool.result` event that follows is the
//! truth; a consumer drops its deltas when that event arrives.

use crate::ids::{CallId, Seq, SessionId, StepId, TurnId};
use serde::{Deserialize, Serialize};

/// One streamed piece of a reply in progress.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveDelta {
    /// The session.
    pub session: SessionId,
    /// The turn.
    pub turn: TurnId,
    /// The step whose reply is streaming.
    pub step: StepId,
    /// The last durable event before this delta.
    pub after_seq: Seq,
    /// The index of the block being written, as in the final `assistant`;
    /// for a call's input or output, the call's place in its step.
    pub block: u32,
    /// What is streaming.
    pub kind: DeltaKind,
    /// The appended text.
    pub text: String,
    /// The call whose input or output this is: the id it is recorded with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<CallId>,
    /// That call's tool, so a reader picks the component before the call
    /// is recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
}

/// What a delta appends to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeltaKind {
    /// Answer text.
    Text,
    /// Reasoning text.
    Reasoning,
    /// A tool call's input, as raw JSON text, while the model writes it.
    ToolInput,
    /// A running tool's output, before its result.
    ToolOutput,
    /// One line saying what a page tool call is doing (revision 7);
    /// `block` is 0. Never logged.
    Activity,
    /// A kind from a newer revision.
    #[serde(untagged)]
    Other(String),
}

/// Output of a running command for the person's view. Not stored, lossy.
/// The durable `tool.result` that follows is the truth; a consumer drops
/// the live text of a call when that event arrives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveOutput {
    /// The session.
    pub session: SessionId,
    /// The call that waits on the command.
    pub call: CallId,
    /// The process id, once the command is a process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<String>,
    /// Cleaned output since the last message of this call.
    pub text: String,
    /// Older text was dropped before `text` because the view was slow.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skipped: bool,
}
