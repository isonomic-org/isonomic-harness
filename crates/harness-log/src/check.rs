// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Is a model request well formed? Run on every request in every test.
//!
//! [`check_request`] lists what is wrong with a request, in the order of
//! its rules: an empty system text; a tool result for a call no earlier
//! assistant message made; a call with no result, or more than one, before
//! the next assistant or user message; two calls with one id; a call with
//! no tool name; content a privacy tag is for, without the tag
//! ([`TAG_RULES`]); a prefill that does not end on an assistant message.

use crate::model::{Message, ModelRequest, Part, Role};
use harness_core::{CallId, PrivacyTag};

/// One privacy rule: when `holds` is true the request must carry `tag`.
pub struct TagRule {
    /// The tag the request must carry.
    pub tag: PrivacyTag,
    /// The violation text, after "untagged ".
    pub label: &'static str,
    /// Whether the request holds what the tag is for.
    pub holds: fn(&ModelRequest) -> bool,
}

/// The privacy rules, in the order they are reported.
pub const TAG_RULES: &[TagRule] = &[TagRule {
    tag: PrivacyTag::ContainsMemory,
    label: "memory",
    holds: holds_memory,
}];

/// Whether any message holds a memory reference, inside a tool result too.
fn holds_memory(request: &ModelRequest) -> bool {
    fn any(parts: &[Part]) -> bool {
        parts.iter().any(|p| match p {
            Part::MemoryRef { .. } => true,
            Part::ToolResult { content, .. } => any(content),
            _ => false,
        })
    }
    request.messages.iter().any(|m| any(&m.content))
}

/// The calls of a message, with their tool names.
fn calls(m: &Message) -> impl Iterator<Item = (&CallId, &str)> {
    m.content.iter().filter_map(|p| match p {
        Part::ToolCall { call, tool, .. } if m.role == Role::Assistant => {
            Some((call, tool.as_str()))
        }
        _ => None,
    })
}

/// The call ids of the results of a message.
fn results(m: &Message) -> impl Iterator<Item = &CallId> {
    m.content.iter().filter_map(|p| match p {
        Part::ToolResult { call, .. } => Some(call),
        _ => None,
    })
}

/// The violations of a request, in rule order; empty when it is well
/// formed. `resume` exempts the calls of the last assistant message from
/// needing a result.
pub fn check_request(request: &ModelRequest, resume: bool) -> Vec<String> {
    let mut out = Vec::new();
    let messages = &request.messages;
    if request.system.is_empty() {
        out.push("empty system text".to_owned());
    }
    // A result needs a call in an earlier assistant message.
    for (i, m) in messages.iter().enumerate() {
        for id in results(m) {
            let made = messages[..i].iter().any(|e| calls(e).any(|(c, _)| c == id));
            if !made {
                out.push(format!("orphan result {id}"));
            }
        }
    }
    // A call has one result before the next assistant or user message.
    let last = messages.iter().rposition(|m| m.role == Role::Assistant);
    for (i, m) in messages.iter().enumerate() {
        let after = messages[i + 1..]
            .iter()
            .take_while(|e| e.role != Role::Assistant && e.role != Role::User);
        for (k, (id, _)) in calls(m).enumerate() {
            if calls(m).take(k).any(|(c, _)| c == id) {
                continue;
            }
            let n = after.clone().flat_map(results).filter(|c| *c == id).count();
            if n == 0 && !(resume && Some(i) == last) {
                out.push(format!("call {id} has no result"));
            } else if n > 1 {
                out.push(format!("call {id} has {n} results"));
            }
        }
    }
    // Call ids are unique: one line per id that repeats, at its first use.
    let all: Vec<(&CallId, &str)> = messages.iter().flat_map(calls).collect();
    for (k, (id, _)) in all.iter().enumerate() {
        let first = !all[..k].iter().any(|(c, _)| c == id);
        if first && all[k + 1..].iter().any(|(c, _)| c == id) {
            out.push(format!("duplicate call {id}"));
        }
    }
    for (id, tool) in &all {
        if tool.is_empty() {
            out.push(format!("call {id} has no tool name"));
        }
    }
    for rule in TAG_RULES {
        if (rule.holds)(request) && !request.privacy.contains(&rule.tag) {
            out.push(format!("untagged {}", rule.label));
        }
    }
    let ends_on_reply = messages.last().is_some_and(|m| m.role == Role::Assistant);
    if request.prefill && !ends_on_reply {
        out.push("prefill without assistant".to_owned());
    }
    out
}
