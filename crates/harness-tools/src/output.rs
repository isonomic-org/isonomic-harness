// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a tool returns.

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

/// Apply an output limit to everything a result holds, measured block by
/// block. Text over `max_bytes` keeps its head and tail with a marker
/// between. A result with other blocks that is over the limit keeps, in
/// order, the ones that fit in half of it; each other one becomes a line
/// of text saying what was left out, and the text is cut to the room that
/// remains. The result records what was cut.
pub fn limit_output(done: ToolDone, max_bytes: usize) -> ToolDone {
    let total: usize = done.content.iter().map(block_bytes).sum();
    let all_text = done.content.iter().all(|b| matches!(b, Block::Text { .. }));
    // Joined text has a line break between blocks.
    let joins = if all_text {
        done.content.len().saturating_sub(1)
    } else {
        0
    };
    if total + joins <= max_bytes {
        return done;
    }
    let mut lines: Vec<String> = Vec::new();
    let mut kept: Vec<Block> = Vec::new();
    let mut room = max_bytes / 2;
    for b in &done.content {
        let size = block_bytes(b);
        match b {
            Block::Text { text } => lines.push(text.clone()),
            other if size <= room => {
                room -= size;
                kept.push(other.clone());
            }
            other => lines.push(format!(
                "[A {} block of {size} bytes was left out: the result was too large.]",
                block_name(other)
            )),
        }
    }
    let text = lines.join("\n");
    let room = max_bytes - (max_bytes / 2 - room);
    let (shown, head, tail) = cut(&text, room);
    let mut content = vec![Block::text(shown)];
    content.extend(kept);
    ToolDone {
        content,
        truncated: Some(Truncation {
            original_bytes: (total + joins) as u64,
            head_bytes: head as u64,
            tail_bytes: tail as u64,
        }),
        ..done
    }
}

/// `text` within `max` bytes: its head and tail with a marker between, and
/// how many bytes of each were kept. Text that fits is kept whole.
fn cut(text: &str, max: usize) -> (String, usize, usize) {
    if text.len() <= max {
        return (text.to_owned(), text.len(), 0);
    }
    let mut head = max * 3 / 4;
    while !text.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail_start = text.len() - (max - max * 3 / 4);
    while !text.is_char_boundary(tail_start) {
        tail_start += 1;
    }
    let omitted = tail_start - head;
    let kept = format!(
        "{}\n[… {omitted} bytes omitted …]\n{}",
        &text[..head],
        &text[tail_start..]
    );
    (kept, head, text.len() - tail_start)
}

fn block_name(b: &Block) -> &str {
    match b {
        Block::Text { .. } => "text",
        Block::Reasoning { .. } => "reasoning",
        Block::Attachment(_) => "attachment",
        Block::Mention { .. } => "mention",
        Block::Json { .. } => "json",
        Block::MemoryRef(_) => "memory_ref",
        Block::Unknown(u) => &u.kind.0,
    }
}

/// About how many bytes a block takes: its text, or its data as JSON.
fn block_bytes(b: &Block) -> usize {
    match b {
        Block::Text { text } | Block::Reasoning { text, .. } => text.len(),
        Block::Attachment(a) => {
            a.name.len() + a.media_type.len() + a.text.as_ref().map_or(0, String::len)
        }
        Block::Mention { target, id, label } => target.len() + id.len() + label.len(),
        Block::Json { value } => value_bytes(value),
        Block::MemoryRef(m) => m.hash.len(),
        Block::Unknown(u) => u
            .fields
            .iter()
            .map(|(k, v)| k.len() + 4 + value_bytes(v))
            .sum(),
    }
}

/// About how many bytes a value takes as JSON, without writing it out.
fn value_bytes(v: &Value) -> usize {
    match v {
        Value::Null | Value::Bool(_) => 5,
        Value::Number(_) => 8,
        Value::String(s) => s.len() + 2,
        Value::Array(items) => 2 + items.iter().map(|i| value_bytes(i) + 1).sum::<usize>(),
        Value::Object(map) => {
            let fields = map.iter().map(|(k, v)| k.len() + 4 + value_bytes(v));
            2 + fields.sum::<usize>()
        }
    }
}
