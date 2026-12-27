// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a tool returns, and the cut of a result over its limit
//! ([`cut`]).

use harness_core::*;

/// A tool's output.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolOutput {
    /// Finished.
    Done(ToolDone),
    /// Ask the person; the answer becomes the result.
    Ask(QuestionSpec),
}

/// A finished call: what becomes its `tool.result`.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolDone {
    /// How it ended.
    pub outcome: ToolOutcome,
    /// What the model sees.
    pub content: Vec<Block>,
    /// The error, for a failure.
    pub error: Option<ErrorInfo>,
    /// Output cut by the output limit.
    pub truncated: Option<Truncation>,
    /// Artifacts written, recorded before the result.
    pub artifacts: Vec<ArtifactEvent>,
    /// Structured facts for the person's view and the audit, recorded as
    /// the result's `meta`. Never part of model history.
    pub meta: Option<Value>,
    /// The memory changes the call made, each recorded as a `memory` event
    /// right after an ok result.
    pub memory: Vec<MemoryEvent>,
}

impl ToolDone {
    /// A success with text.
    pub fn ok(text: impl Into<String>) -> Self {
        Self::with(ToolOutcome::Ok, vec![Block::text(text)], None)
    }

    /// A success with structured data.
    pub fn json(value: Value) -> Self {
        Self::with(ToolOutcome::Ok, vec![Block::Json { value }], None)
    }

    /// A readable failure.
    pub fn error(code: &str, message: &str) -> Self {
        Self::with(
            ToolOutcome::Error,
            vec![Block::text(message)],
            Some(ErrorInfo::new(code, message)),
        )
    }

    /// Denied, with a reason the model can read.
    pub fn denied(reason: &str) -> Self {
        Self::with(ToolOutcome::Denied, vec![Block::text(reason)], None)
    }

    /// A denial made by a rule, not by a person: outcome `denied`, the
    /// reason as text, and the code in `error`.
    pub fn denied_as(code: &str, reason: &str) -> Self {
        Self::with(
            ToolOutcome::Denied,
            vec![Block::text(reason)],
            Some(ErrorInfo::new(code, reason)),
        )
    }

    /// Timed out.
    pub fn timeout(message: &str) -> Self {
        Self::with(
            ToolOutcome::Timeout,
            vec![Block::text(message)],
            Some(ErrorInfo::new("tool.timeout", message)),
        )
    }

    /// Cancelled before it finished.
    pub fn cancelled() -> Self {
        Self::with(
            ToolOutcome::Cancelled,
            vec![Block::text("The call was cancelled before it finished.")],
            None,
        )
    }

    fn with(outcome: ToolOutcome, content: Vec<Block>, error: Option<ErrorInfo>) -> Self {
        Self {
            meta: None,
            memory: Vec::new(),
            outcome,
            content,
            error,
            truncated: None,
            artifacts: Vec::new(),
        }
    }
}

/// A question the ask-user tool puts to the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionSpec {
    /// What is asked.
    pub prompt: String,
    /// Choices.
    pub options: Vec<Choice>,
    /// More than one choice allowed.
    pub multiple: bool,
    /// Free text allowed.
    pub free_text: bool,
}

mod cut;
pub use cut::{kept_text, limit_kept, limit_output};
