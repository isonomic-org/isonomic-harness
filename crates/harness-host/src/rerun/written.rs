// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Calls the model wrote as reply text, given back to a re-run as reply
//! text, so the loop reads them out of it again and answers them as it
//! did: with the same correction, `meta.repaired` and logged input. One
//! that could not be read is given back as written; one that was read, in
//! tags with its name and input. They go where reading them out leaves
//! the reply's text as it was recorded; when no place does, they are
//! given back as calls.

use crate::memory::scripted::Events;
use harness_core::*;
use harness_log::ModelEvent;
use harness_tools::{text_calls, without_calls};
use std::collections::BTreeMap;

/// A call written as text, as the log has it.
pub(super) struct Written {
    /// The reply it was in, by its index in the script's replies.
    pub(super) reply: usize,
    /// Its call event in that reply.
    pub(super) at: usize,
    /// The tool as written.
    pub(super) tool: String,
    /// Whether its name and input were read.
    pub(super) read: bool,
    /// The text it is given back as.
    pub(super) text: String,
}

impl Written {
    /// The call `c`, whose event is `at` in reply `reply`.
    pub(super) fn new(reply: usize, at: usize, c: &ToolCall) -> Self {
        let text = match &c.input_raw {
            Some(raw) => raw.clone(),
            None => {
                let name = Value::from(c.tool.as_str());
                let call = Value::object([("name", name), ("arguments", c.input.clone())]);
                format!("<tool_call>{}</tool_call>", call.to_json())
            }
        };
        let (tool, read) = (c.tool.clone(), c.input_raw.is_none());
        Self {
            reply,
            at,
            tool,
            read,
            text,
        }
    }
}

/// Each reply's calls written as text put back into its text, for a
/// session offering `names`.
pub(super) fn restore(replies: &mut [(String, Events)], written: Vec<Written>, names: &[String]) {
    let mut by_reply: BTreeMap<usize, Vec<Written>> = BTreeMap::new();
    for w in written {
        by_reply.entry(w.reply).or_default().push(w);
    }
    for (r, calls) in by_reply {
        let Some((_, events)) = replies.get_mut(r) else {
            continue;
        };
        let is_call = |at: &usize| matches!(events.get(*at), Some(Ok(ModelEvent::ToolCall { .. })));
        if !calls.iter().map(|c| &c.at).all(is_call) {
            continue;
        }
        let mut rest = events.clone();
        for c in calls.iter().rev() {
            let _ = rest.remove(c.at);
        }
        if let Some(placed) = place(rest, &calls, names) {
            *events = placed;
        }
    }
}

/// `events` with `calls` written into their text where reading them out
/// again leaves it as it is.
fn place(mut events: Events, calls: &[Written], names: &[String]) -> Option<Events> {
    let done = match events.last() {
        Some(Ok(ModelEvent::Done { .. })) => events.len() - 1,
        _ => events.len(),
    };
    let is_text = |e: &Result<ModelEvent, ErrorInfo>| matches!(e, Ok(ModelEvent::Text(_)));
    let run_end = done;
    let run_start = (0..run_end)
        .rev()
        .take_while(|&i| is_text(&events[i]))
        .last()
        .unwrap_or(run_end);
    // No text just before the end: a block of their own, which goes.
    if run_start == run_end {
        let alone = joined(calls, "");
        if !reads_back(&alone, "", calls, names) {
            return None;
        }
        events.insert(done, Ok(ModelEvent::Text(alone)));
        return Some(events);
    }
    let pieces: Vec<String> = (events[run_start..run_end].iter())
        .map(|e| match e {
            Ok(ModelEvent::Text(t)) => t.clone(),
            _ => String::new(),
        })
        .collect();
    let text = pieces.concat();
    let starts = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1));
    let mut at = starts.filter(|&p| p < text.len()).chain([text.len()]);
    let p = at.find(|&p| {
        let candidate = format!("{}{}{}", &text[..p], insert(calls, p, &text), &text[p..]);
        reads_back(&candidate, &text, calls, names)
    })?;
    // Into the event that holds byte `p`, or the last one at the end.
    let mut offset = 0;
    for (k, piece) in pieces.iter().enumerate() {
        let last = k + 1 == pieces.len();
        if p < offset + piece.len() || last {
            let local = p - offset;
            let t = format!(
                "{}{}{}",
                &piece[..local],
                insert(calls, p, &text),
                &piece[local..]
            );
            events[run_start + k] = Ok(ModelEvent::Text(t));
            break;
        }
        offset += piece.len();
    }
    Some(events)
}

/// The calls as written at byte `p` of `text`: each on its own line
/// before more text, one after another at its end.
fn insert(calls: &[Written], p: usize, text: &str) -> String {
    match p < text.len() {
        true => calls.iter().map(|c| format!("{}\n", c.text)).collect(),
        false => joined(calls, "\n"),
    }
}

fn joined(calls: &[Written], sep: &str) -> String {
    let texts: Vec<&str> = calls.iter().map(|c| c.text.as_str()).collect();
    texts.join(sep)
}

/// Whether reading the calls out of `candidate` finds `calls` and
/// leaves `text`.
fn reads_back(candidate: &str, text: &str, calls: &[Written], names: &[String]) -> bool {
    let found = text_calls(candidate, names);
    let same = |(f, c): (&harness_tools::TextCall, &Written)| f.tool == c.tool && f.read == c.read;
    found.len() == calls.len()
        && found.iter().zip(calls).all(same)
        && without_calls(candidate, &found) == text
}
