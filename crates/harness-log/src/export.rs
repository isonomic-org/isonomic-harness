// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! One session as a Markdown transcript (rule MEM-22): the title, when it
//! started, then per turn the person's words as a block quote, the tools
//! used, and the replies as they were written. Reasoning, the input of
//! tool calls, and title and summary steps are left out. Memory in a
//! context record is filled through `resolve`, so a deleted memory reads
//! `[memory deleted]` and never its former text.

pub mod redact;

use crate::memory::block_parts;
use crate::model::Part;
use harness_core::memory::Resolved;
use harness_core::text::{prefix, utc_minute};
use harness_core::*;
use std::collections::BTreeMap;

/// What [`markdown`] adds beside the conversation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExportOptions {
    /// Tool results too, each cut to 2,000 bytes, in fenced blocks.
    pub tools_full: bool,
    /// The context records too, as block quotes headed "Context".
    pub context: bool,
}

/// The longest tool result [`ExportOptions::tools_full`] shows.
const RESULT_MAX: usize = 2_000;
const FENCE: &str = "````";

fn quote(text: &str) -> String {
    let lines: Vec<String> = text.lines().map(|l| format!("> {l}")).collect();
    lines.join("\n")
}

fn texts(content: &[Block]) -> String {
    let all: Vec<&str> = content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    all.join("\n")
}

/// A reply as it was written, with a closing fence when it opened one
/// it never closed.
fn reply(text: &str) -> String {
    let fences = text.lines().filter(|l| l.starts_with("```")).count();
    match fences % 2 {
        1 => format!("{text}\n```"),
        _ => text.to_owned(),
    }
}

/// The person's message: their words, a skill they started, the files
/// they attached.
fn message(content: &[Block]) -> String {
    let mut out = Vec::new();
    let words = texts(content);
    if !words.trim().is_empty() {
        out.push(quote(&words));
    }
    for b in content {
        match b {
            Block::Skill(s) => out.push(format!("> (skill: {})", s.name)),
            Block::Attachment(a) => out.push(format!("> (file: {})", a.name)),
            _ => {}
        }
    }
    out.join("\n")
}

/// A context record with its memory filled.
fn context(system: &System, resolve: &dyn Fn(&MemoryRef) -> Resolved) -> String {
    let mut text = String::new();
    for p in block_parts(system) {
        match p {
            Part::Context { text: t } => {
                text.push_str(&t);
                text.push_str("\n\n");
            }
            Part::Text { text: t } => text.push_str(&t),
            Part::MemoryRef { id, revision, hash } => {
                let r = MemoryRef { id, revision, hash };
                text.push_str(resolve(&r).shown());
            }
            _ => {}
        }
    }
    format!("> Context:\n{}", quote(text.trim_end()))
}

/// One session as Markdown. `resolve` answers for each memory reference.
pub fn markdown(
    events: &[SessionEvent],
    title: Option<&str>,
    resolve: &dyn Fn(&MemoryRef) -> Resolved,
    options: &ExportOptions,
) -> String {
    let title = title.map(str::trim).filter(|t| !t.is_empty());
    let mut out = format!("# {}", title.unwrap_or("Untitled conversation"));
    if let Some(start) = events
        .iter()
        .find(|e| matches!(e.event, Event::SessionStart(_)))
    {
        out.push_str(&format!("\n\nStarted {} UTC", utc_minute(start.at)));
    }
    let mut purposes: BTreeMap<StepId, Purpose> = BTreeMap::new();
    let mut results: BTreeMap<&CallId, &ToolResult> = BTreeMap::new();
    for e in events {
        match (&e.event, &e.step) {
            (Event::StepStart(s), Some(step)) => {
                purposes.insert(step.clone(), s.purpose.clone());
            }
            (Event::ToolResult(r), _) => {
                results.insert(&r.call, r);
            }
            _ => {}
        }
    }
    let reply_step = |e: &SessionEvent| {
        let p = e.step.as_ref().and_then(|s| purposes.get(s));
        p.is_none_or(|p| *p == Purpose::Reply)
    };
    // Per turn: the person's words, the context, the tools used, then
    // the replies.
    let mut turns: Vec<(Option<&TurnId>, [Vec<String>; 4])> = Vec::new();
    for e in events {
        let (slot, part) = match &e.event {
            Event::User(u) => (0, message(&u.content)),
            Event::System(s) if options.context && s.origin == SystemOrigin::Context => {
                (1, context(s, resolve))
            }
            Event::ToolCall(c) if reply_step(e) => {
                let result = results.get(&c.call);
                let mut item = format!("- Used {}", c.tool);
                if let Some(code) = result.and_then(|r| r.error.as_ref()) {
                    item.push_str(&format!(" (failed: {})", code.code));
                }
                if let Some(r) = result.filter(|_| options.tools_full) {
                    let all = texts(&r.content);
                    let shown = prefix(&all, RESULT_MAX);
                    let cut = if shown.len() < all.len() { "..." } else { "" };
                    item.push_str(&format!("\n\n{FENCE}\n{shown}{cut}\n{FENCE}"));
                }
                (2, item)
            }
            Event::Assistant(a) if reply_step(e) => (3, reply(&texts(&a.content))),
            _ => continue,
        };
        if part.trim().is_empty() {
            continue;
        }
        let turn = e.turn.as_ref();
        if turns
            .last()
            .is_none_or(|(t, _)| *t != turn || turn.is_none())
        {
            turns.push((turn, Default::default()));
        }
        if let Some((_, parts)) = turns.last_mut() {
            parts[slot].push(part);
        }
    }
    for (_, [said, contexts, tools, replies]) in &turns {
        let parts = said.iter().chain(contexts);
        let list = (!tools.is_empty()).then(|| tools.join("\n"));
        for part in parts.chain(list.iter()).chain(replies) {
            out.push_str("\n\n");
            out.push_str(part);
        }
    }
    out.push('\n');
    out
}
