// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Model history, derived from the log alone.
//!
//! [`request_for`] rebuilds the request a step made from the events before
//! it. The loop builds every request with the same function, so replaying a
//! log reproduces each request byte for byte.
//!
//! The rules (see `docs/schema.md`):
//! - the system prompt is the latest `system(preset)`; a turn's
//!   `system(context)` goes in front of that turn's user message;
//! - only `reply` steps contribute; reasoning never does;
//! - attempts, and turns that ended `rejected` or `refused`, are left out;
//! - a reply with `continues` extends the last assistant message;
//! - tool results follow their assistant message in call order; a result
//!   without a step id goes with its call's step while that step is open,
//!   and otherwise stands where it is in the log, before the next message;
//! - `compacted` trims results to head and tail and replaces summarized
//!   turns with one summary message (`history/summary.rs`);
//! - a summary step asks on the conversation's own prefix: the reply's
//!   system text and tools, the history without its turn, then the
//!   instruction as the last user message.

use crate::model::*;
use crate::view::live::{has_memory, Globals, Live};
pub(crate) use crate::view::live::{in_reply, purposes, texts};
use harness_core::*;

pub mod outside;
mod prompts;
mod summary;
mod title;

#[allow(deprecated)]
pub use prompts::SUMMARY_ASK;
pub use prompts::{clip, trim_text, NOT_SHOWN, SUMMARY_PROMPT, TITLE_PROMPT};
pub use summary::{
    carried_text, carry_for, is_summary_ask, summary_ask, summary_text, CARRIED_HEAD, SUMMARY_LEAD,
};
pub use title::heuristic_title;
use title::title_messages;

/// Why a request could not be derived.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryError {
    /// No `step.start` with this id.
    NoSuchStep(StepId),
    /// A fork's point is not in its parent's log.
    NoForkPoint {
        /// The parent.
        from: SessionId,
        /// The parent's seq the fork was made at.
        at: Seq,
    },
    /// A memory revision the request names no longer matches its hash.
    MemoryChanged(MemoryId),
    /// A memory revision the request names was not looked up.
    MemoryUnknown(MemoryId),
}

impl core::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            HistoryError::NoSuchStep(s) => write!(f, "no step {s}"),
            HistoryError::NoForkPoint { from, at } => {
                write!(f, "the fork point, seq {at} of {from}, is not in its log")
            }
            HistoryError::MemoryChanged(id) => {
                write!(f, "memory {id} does not match the revision the log names")
            }
            HistoryError::MemoryUnknown(id) => write!(f, "memory {id} was not looked up"),
        }
    }
}

impl std::error::Error for HistoryError {}

/// A fork's full history: the parent's events through the fork point, then
/// the child's own. `parent` must itself be resolved if it is a fork. A
/// child that is not a fork is its own history. A fork point the parent's
/// log does not hold is an error: the fork's history is not known.
pub fn resolve_fork(
    parent: &[SessionEvent],
    child: &[SessionEvent],
) -> Result<Vec<SessionEvent>, HistoryError> {
    let point = child.iter().find_map(|e| match &e.event {
        Event::Forked(f) => Some((f.from.clone(), f.at_seq)),
        _ => None,
    });
    let Some((from, at)) = point else {
        return Ok(child.to_vec());
    };
    let Some(end) = parent.iter().position(|e| e.session == from && e.seq == at) else {
        return Err(HistoryError::NoForkPoint { from, at });
    };
    Ok(parent[..=end].iter().chain(child).cloned().collect())
}

/// The request `step` made, rebuilt from `events` (a resolved history).
pub fn request_for(events: &[SessionEvent], step: &StepId) -> Result<ModelRequest, HistoryError> {
    let idx = events
        .iter()
        .position(|e| e.step.as_ref() == Some(step) && matches!(e.event, Event::StepStart(_)))
        .ok_or_else(|| HistoryError::NoSuchStep(step.clone()))?;
    let Event::StepStart(ss) = &events[idx].event else {
        unreachable!("position matched a step.start")
    };
    let prefix = &events[..idx];
    let turn = events[idx].turn.as_ref();
    let base = |system: String, messages: Vec<Message>| ModelRequest {
        model: ss.model.clone(),
        params: ss.params.clone(),
        system,
        messages,
        tools: Vec::new(),
        prefill: false,
        privacy: Vec::new(),
        redacted: Vec::new(),
        as_of: events[idx].at,
        hints: Default::default(),
    };
    let mut req = match ss.purpose {
        Purpose::Title => base(TITLE_PROMPT.into(), title_messages(prefix)),
        Purpose::Summary => {
            let mut messages = history(prefix, turn);
            messages.push(summary_ask());
            let mut req = base(system_prompt(prefix), messages);
            req.tools = reply_tools(&events[..=idx]);
            req
        }
        _ => {
            let framed = outside::marks(prefix).0;
            let messages = messages_of(fresh(prefix, turn), None, framed);
            let mut req = base(system_prompt(prefix), messages);
            req.tools = reply_tools(&events[..=idx]);
            // A continue extends the partial reply the history ends on; a
            // turn a restart cut off with none goes on from its history.
            let on_reply = req
                .messages
                .last()
                .is_some_and(|m| m.role == Role::Assistant);
            req.prefill = on_reply && is_continue_start(prefix, turn);
            req
        }
    };
    crate::pictures::place(&mut req.messages, crate::pictures::sees(ss));
    hold_memory(&mut req, ss.memory_policy.as_ref());
    if ss.purpose != Purpose::Title {
        outside::apply(&mut req, outside::marks(prefix).1);
    }
    Ok(req)
}

/// The part of `prefix` a turn's requests read: from its `turn.start` when
/// that is marked fresh (a capture's turn), else all of it.
fn fresh<'a>(prefix: &'a [SessionEvent], turn: Option<&TurnId>) -> &'a [SessionEvent] {
    let start = prefix.iter().rposition(|e| {
        e.turn.as_ref() == turn && matches!(&e.event, Event::TurnStart(t) if t.fresh)
    });
    match (turn, start) {
        (Some(_), Some(i)) => &prefix[i..],
        _ => prefix,
    }
}

/// Withholds the memory of a request whose step withholds it, else tags
/// a request that holds memory.
pub(crate) fn hold_memory(req: &mut ModelRequest, policy: Option<&MemoryPolicy>) {
    let withheld = matches!(policy, Some(MemoryPolicy::Withheld | MemoryPolicy::Off));
    if withheld {
        crate::recall::withhold_memory(req);
    } else if req.messages.iter().any(|m| has_memory(&m.content)) {
        req.privacy.push(PrivacyTag::ContainsMemory);
    }
}

/// The tool list of the last reply `step.start` of `events` that carried
/// one.
fn reply_tools(events: &[SessionEvent]) -> Vec<ToolSpec> {
    events
        .iter()
        .rev()
        .find_map(|e| match &e.event {
            Event::StepStart(s) if s.purpose == Purpose::Reply => s.tools.clone(),
            _ => None,
        })
        .unwrap_or_default()
}

fn system_prompt(prefix: &[SessionEvent]) -> String {
    prefix
        .iter()
        .rev()
        .find_map(|e| match &e.event {
            Event::System(s) if s.origin == SystemOrigin::Preset => Some(s.text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn is_continue_start(prefix: &[SessionEvent], turn: Option<&TurnId>) -> bool {
    let Some(turn) = turn else { return false };
    let mut cause = None;
    for e in prefix.iter().filter(|e| e.turn.as_ref() == Some(turn)) {
        match &e.event {
            Event::TurnStart(t) => cause = Some(t.cause.clone()),
            Event::StepStart(s) if s.purpose == Purpose::Reply => return false,
            _ => {}
        }
    }
    cause == Some(Cause::Continue)
}

/// The conversation as model messages. `skip` leaves out one turn (the
/// current turn of a summary step).
pub fn history(events: &[SessionEvent], skip: Option<&TurnId>) -> Vec<Message> {
    messages_of(events, skip, outside::marks(events).0)
}

/// The messages of `events`, outside content framed when `framed`.
fn messages_of(events: &[SessionEvent], skip: Option<&TurnId>, framed: bool) -> Vec<Message> {
    let purposes = purposes(events);
    let globals = Globals::of(events, skip, &purposes);
    let mut live = Live::new(None);
    live.set_frame(framed);
    for e in events {
        live.push(e, &globals, &purposes);
    }
    live.into_messages()
}
