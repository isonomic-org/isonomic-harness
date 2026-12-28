// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Event payloads. Optional fields are left out when empty, so a log carries
//! only what happened.

use crate::block::{Block, MemoryRef};
use crate::error::{is_false, ErrorInfo};
use crate::ids::*;
use crate::kinds::*;
use crate::value::Value;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod partial;
mod session;
mod usage;
pub use partial::{extend_reply, reply_mark, unsaved_reply, AssistantPartial, PARTIAL_SAVE_MS};
pub use session::*;
pub use usage::Usage;

fn is_zero32(n: &u32) -> bool {
    *n == 0
}

/// `forked`: the session's history starts with the parent's events up to
/// and including `at_seq`, which is always at a turn boundary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forked {
    /// The session forked from.
    pub from: SessionId,
    /// The last parent event shared.
    pub at_seq: Seq,
    /// The last parent turn shared, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_turn: Option<TurnId>,
    /// Edit, regenerate or another branch.
    pub reason: ForkReason,
}

/// `system`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct System {
    /// Preset, context or notice.
    pub origin: SystemOrigin,
    /// The exact text the model sees.
    pub text: String,
    /// For context: what the context link added, structured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<RequestContext>,
    /// For context: the session's memory block, by reference.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memory: Vec<MemoryRef>,
    /// For context: whether memory was used, withheld or off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_policy: Option<MemoryPolicy>,
    /// For context: how `memory` is laid out as the block (revision 9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_layout: Option<crate::memory::MemoryLayout>,
    /// The text quotes untrusted content (a command's output); it sets the
    /// untrusted flag as a tool result would (revision 10).
    #[serde(default, skip_serializing_if = "is_false")]
    pub untrusted: bool,
}

/// What the context link adds to a turn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestContext {
    /// The person's local date, `YYYY-MM-DD`.
    pub date: String,
    /// Their time zone, such as `America/New_York`.
    pub time_zone: String,
    /// Their language, such as `en`.
    pub language: String,
    /// Their location, only when they opted in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// The names of the app's linked folders, so the model does not spend a
    /// call to learn them (tool kits).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// The instruction files this record placed, changed or removed
    /// (revision 9).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instructions: Vec<crate::notes::NotesEntry>,
    /// The screen part of this turn, when one was included (revision 13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<Box<crate::screen::ScreenNote>>,
    /// Why a glance the person asked for was not taken: one of
    /// [`crate::screen::SKIP_REASONS`] (revision 13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_skipped: Option<String>,
    /// The code of a glance that failed (revision 13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_failed: Option<String>,
    /// The line of a glance that failed, on its way to the context text.
    /// Never written: only the code is kept.
    #[serde(skip)]
    pub screen_line: Option<String>,
}

/// `turn.start`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnStart {
    /// What opened the turn.
    pub cause: Cause,
    /// For a wake: what woke the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake: Option<Wake>,
    /// For cause `capture`: the capture this turn finishes (revision 14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture: Option<crate::CaptureId>,
    /// Requests of this turn hold the system prompt and this turn only
    /// (revision 14).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fresh: bool,
}

/// What woke a session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wake {
    /// Schedule, heartbeat, channel or webhook.
    pub source: WakeSource,
    /// The trigger's id.
    pub id: String,
}

/// `user`: the input that opened the turn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct User {
    /// Text, attachments and mentions.
    pub content: Vec<Block>,
}

/// `step.start`: everything about the request besides history.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepStart {
    /// Reply, title or summary.
    pub purpose: Purpose,
    /// The model id.
    pub model: String,
    /// Request parameters.
    pub params: Params,
    /// The tool set, present when it differs from the last step that had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ToolSpec>>,
    /// Whether memory reached this request: used, withheld or off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_policy: Option<MemoryPolicy>,
    /// The model reads images: the image parts of the history were sent
    /// with this request (revision 12). Written for reply steps only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vision: bool,
}

/// Request parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Params {
    /// The output limit.
    pub max_output_tokens: u32,
    /// The reasoning level.
    pub reasoning: Reasoning,
    /// Provider options, passed through.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, Value>,
}

/// A tool as offered to the model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    /// The name the model calls.
    pub name: String,
    /// What it does, for the model.
    pub description: String,
    /// JSON Schema for its input.
    pub input_schema: Value,
    /// Engine, client, cell or display.
    pub kind: ToolKind,
    /// What it may do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    /// How it runs alongside other calls.
    pub concurrency: Concurrency,
    /// The kind of thing a kit tool touches (tool kits). Absent on every
    /// other tool, which then skips resolving.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ScopeKind>,
}

/// `assistant`: a reply the model completed or that was sealed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Assistant {
    /// Reasoning and text blocks. Tool calls follow as `tool.call` events.
    pub content: Vec<Block>,
    /// Why it stopped.
    pub stop: StopReason,
    /// The compact stream that produced it.
    pub stream: Vec<Chunk>,
    /// Tokens used by the request that produced it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// For a continue: the `seq` of the sealed reply this one extends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues: Option<Seq>,
}

/// One stretch of streamed output: `[block, bytes, at_ms]`. `block` indexes
/// `content`; `bytes` of UTF-8 were appended to it (always ending on a
/// character boundary); `at_ms` is the time since the step started.
/// Playing the chunks in order rebuilds the reply at its original pace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chunk(pub u32, pub u32, pub u32);

/// `attempt`: a request that did not produce a kept reply.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    /// Error, cancelled or refused.
    pub outcome: AttemptOutcome,
    /// The error, for an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorInfo>,
    /// What streamed before it ended, or the refusal text. Display only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content: Vec<Block>,
    /// Tokens used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// Its index in the request series (0 is the first try).
    #[serde(default, skip_serializing_if = "is_zero32")]
    pub retry: u32,
    /// True when the host retries the same request next.
    #[serde(default, skip_serializing_if = "is_false")]
    pub will_retry: bool,
}

/// `tool.call`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    /// The call.
    pub call: CallId,
    /// The tool's name.
    pub tool: String,
    /// Engine, client, cell or display.
    pub kind: ToolKind,
    /// The input, parsed.
    pub input: Value,
    /// The model's raw input, only when it did not parse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_raw: Option<String>,
    /// The tool's declared effects.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    /// Calls with the same batch number ran concurrently.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<u32>,
    /// A delegated session this call created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child: Option<SessionId>,
}

/// `tool.result`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolResult {
    /// The call.
    pub call: CallId,
    /// How it ended.
    pub outcome: ToolOutcome,
    /// What the model sees: output, or a readable failure or denial reason.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content: Vec<Block>,
    /// The error, for an error or timeout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorInfo>,
    /// The tool's output limit cut the middle out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<Truncation>,
    /// How long it ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    /// For a display call only: shown, retry or fallback (revision 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<DisplayOutcome>,
    /// Structured facts for the person's view and the audit: scope,
    /// backend, exit code, changed path, pre-image id (tool kits). Never
    /// part of model history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Value>,
}

impl ToolResult {
    /// A string field of the result's meta.
    pub fn meta_str(&self, key: &str) -> Option<&str> {
        self.meta.as_ref()?.get(key)?.as_str()
    }
}

/// Output kept from a long result: the first and last bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Truncation {
    /// The full size.
    pub original_bytes: u64,
    /// Bytes kept from the start.
    pub head_bytes: u64,
    /// Bytes kept from the end.
    pub tail_bytes: u64,
}

/// `artifact`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactEvent {
    /// The artifact.
    pub artifact: ArtifactId,
    /// This version, from 1.
    pub version: u32,
    /// Create or update.
    pub op: ArtifactOp,
    /// Its title.
    pub title: String,
    /// The body's media type.
    pub media_type: String,
    /// The body in the blob store.
    pub blob: BlobId,
    /// The body's size.
    pub bytes: u64,
    /// The tool call that wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<CallId>,
}

/// `title`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Title {
    /// The title.
    pub title: String,
    /// Model, heuristic or user.
    pub source: TitleSource,
}

impl Title {
    /// The longest title kept, in bytes. A title is in every page of a
    /// session list.
    pub const MAX_BYTES: usize = 200;

    /// A title the harness made (the model's, or the heuristic one) as it
    /// is kept: control characters as spaces, trimmed, and cut on a
    /// character to at most [`Title::MAX_BYTES`].
    pub fn tidy(text: &str) -> String {
        let plain: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let plain = plain.trim();
        let mut end = plain.len().min(Self::MAX_BYTES);
        while !plain.is_char_boundary(end) {
            end -= 1;
        }
        plain[..end].trim_end().to_owned()
    }
}

/// `step.end`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepEnd {
    /// How it ended.
    pub outcome: StepOutcome,
    /// From `step.start` to now.
    pub duration_ms: u64,
    /// Tokens for every attempt in the step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
}

/// `turn.end`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnEnd {
    /// How it closed.
    pub stop: TurnStop,
    /// Steps it ran (post-turn steps not counted).
    pub steps: u32,
    /// From `turn.start` to now.
    pub duration_ms: u64,
    /// Tokens for the whole turn.
    pub usage: Usage,
    /// A short sentence, for rejected, failed and budget stops.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The error, for a failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorInfo>,
    /// The budget hit, for a budget stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<BudgetHit>,
}

/// A budget that stopped a turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetHit {
    /// Which budget.
    pub kind: BudgetKind,
    /// Its limit.
    pub limit: u64,
    /// What was used.
    pub used: u64,
}

/// `compacted`: applies to model history from here on; replay applies it at
/// the same point, so rebuilt requests stay exact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compacted {
    /// The last event the compaction covers.
    pub through_seq: Seq,
    /// Tool results trimmed to head and tail.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trimmed: Vec<Trim>,
    /// Older turns replaced by a summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<Summary>,
    /// Estimated history tokens before.
    pub tokens_before: u64,
    /// Estimated history tokens after.
    pub tokens_after: u64,
}

/// A trimmed tool result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trim {
    /// The call whose result was trimmed.
    pub call: CallId,
    /// The result's size.
    pub original_bytes: u64,
    /// Bytes kept from the start.
    pub head_bytes: u64,
    /// Bytes kept from the end.
    pub tail_bytes: u64,
}

/// A summary that replaces whole turns in model history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    /// The summary the model sees.
    pub text: String,
    /// The turns it replaces.
    pub turns: Vec<TurnId>,
    /// The summarised turns whose typed user text is shown word for word
    /// after the summary, in log order (revision 2). Decided when the
    /// event is written, so a replay does not depend on a profile table.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub carry: Vec<TurnId>,
}
