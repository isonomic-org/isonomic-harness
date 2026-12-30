// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A model request as readable lines, for snapshots a reviewer can read:
//! what the model saw, part by part, with the system text and the tool
//! set as a size and a digest.
//!
//! Line 1 is `<SYSTEM <n> bytes <digest>>` and line 2 `<TOOLS <n>
//! <digest>>`. Then each message gives one line per part: `<role>: <text>`
//! for text, context and summary parts; `call <tool> <input>` for a call,
//! its input as compact JSON; `result <outcome> <text>` for a result; and
//! `<role>: [<kind>]` for any other part. A line break in a text is shown
//! as `\n`; a text longer than [`SNAPSHOT_LINE`] characters is cut there
//! and marked ` [+<k>]`, `k` the characters dropped.

use crate::model::{Message, ModelRequest, Part, Role};
use harness_core::future::fnv1a64;
use harness_core::{ToolOutcome, ToolSpec};

/// The longest text a context snapshot line shows, in characters, after
/// the line's prefix (`user: `, `call `, `result `).
pub const SNAPSHOT_LINE: usize = 160;

/// A request as readable lines, ending in a line break. The same request
/// always gives the same text.
pub fn context_snapshot(request: &ModelRequest) -> String {
    let system = &request.system;
    let tools: Vec<String> = request.tools.iter().map(rendering).collect();
    let mut out = format!(
        "<SYSTEM {} bytes {}>\n<TOOLS {} {}>\n",
        system.len(),
        fnv1a64(system.as_bytes()),
        tools.len(),
        fnv1a64(tools.join("\n").as_bytes()),
    );
    for message in &request.messages {
        for part in &message.content {
            let (prefix, body) = line(message, part);
            out.push_str(&prefix);
            out.push_str(&cut(&body.replace('\n', "\\n")));
            out.push('\n');
        }
    }
    out
}

/// A spec as the model is offered it: its name, description and input
/// schema as compact JSON, run together. Its length is the spec's size.
fn rendering(spec: &ToolSpec) -> String {
    let schema = serde_json::to_string(&spec.input_schema).unwrap_or_default();
    format!("{}{}{schema}", spec.name, spec.description)
}

/// The prefix and the text of one part's line.
fn line(message: &Message, part: &Part) -> (String, String) {
    let role = role(message.role);
    match part {
        Part::Text { text } | Part::Context { text } | Part::Summary { text } => {
            (format!("{role}: "), text.clone())
        }
        Part::ToolCall { tool, input, .. } => {
            let input = serde_json::to_string(input).unwrap_or_default();
            ("call ".into(), format!("{tool} {input}"))
        }
        Part::ToolResult {
            outcome, content, ..
        } => {
            let texts: Vec<String> = content.iter().map(inner).collect();
            (
                "result ".into(),
                format!("{} {}", outcome_name(outcome), texts.join(" ")),
            )
        }
        other => (format!("{role}: "), format!("[{}]", kind(other))),
    }
}

/// A part inside a result: its text, or its kind in brackets.
fn inner(part: &Part) -> String {
    match part {
        Part::Text { text } | Part::Context { text } | Part::Summary { text } => text.clone(),
        other => format!("[{}]", kind(other)),
    }
}

fn role(role: Role) -> &'static str {
    match role {
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::Tool => "tool",
    }
}

/// A part's type name, as it is encoded.
fn kind(part: &Part) -> &'static str {
    match part {
        Part::Text { .. } => "text",
        Part::Context { .. } => "context",
        Part::Summary { .. } => "summary",
        Part::Attachment { .. } => "attachment",
        Part::Mention { .. } => "mention",
        Part::Json { .. } => "json",
        Part::MemoryRef { .. } => "memory_ref",
        Part::ToolCall { .. } => "tool_call",
        Part::ToolResult { .. } => "tool_result",
        Part::Image { .. } => "image",
    }
}

fn outcome_name(outcome: &ToolOutcome) -> String {
    match outcome {
        ToolOutcome::Other(name) => name.clone(),
        known => serde_json::to_value(known)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default(),
    }
}

/// `text` cut to [`SNAPSHOT_LINE`] characters, with the mark of the cut.
fn cut(text: &str) -> String {
    let count = text.chars().count();
    if count <= SNAPSHOT_LINE {
        return text.to_owned();
    }
    let kept: String = text.chars().take(SNAPSHOT_LINE).collect();
    format!("{kept} [+{}]", count - SNAPSHOT_LINE)
}
