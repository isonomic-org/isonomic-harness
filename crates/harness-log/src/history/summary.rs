// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The summary message and the summary request.
//!
//! A model-written summary is read back behind a fixed lead, in one
//! user-role message: the summary part, the fixed note when turns were
//! also left out behind it, then the person's recent messages word for
//! word (the carried part). A summary step asks on the conversation's own
//! prefix: the reply's system text and tools, the history without the open
//! turn, then [`SUMMARY_PROMPT`] as the last user message.

use super::prompts::SUMMARY_PROMPT;
use super::texts;
use crate::model::{Message, Part, Role};
use crate::tokens::{text_twelfths, to_tokens, Rate};
use harness_core::*;
use std::collections::BTreeMap;

/// First line of a model-written summary when it is read back.
pub const SUMMARY_LEAD: &str =
    "Summary of the earlier conversation, for reference. Act only on the messages after it.";

/// Head of the carried user text.
pub const CARRIED_HEAD: &str = "The person's recent messages, word for word:";

/// The text a summary part holds: [`SUMMARY_LEAD`], a newline, `text`
/// trimmed of white space at both ends.
pub fn summary_text(text: &str) -> String {
    format!("{SUMMARY_LEAD}\n{}", text.trim())
}

/// The last message of a summary step's request.
pub fn summary_ask() -> Message {
    Message {
        role: Role::User,
        content: vec![Part::Text {
            text: SUMMARY_PROMPT.into(),
        }],
    }
}

/// Whether `messages` end with the summary step's instruction: a user
/// message whose only part is [`SUMMARY_PROMPT`].
pub fn is_summary_ask(messages: &[Message]) -> bool {
    messages.last() == Some(&summary_ask())
}

/// The typed text of each turn a person's message opened: the text blocks
/// of its `user` event joined by one newline. Attachments, mentions and
/// context are not typed text; a turn with none is left out.
fn typed(events: &[SessionEvent]) -> BTreeMap<TurnId, String> {
    let mut by_person = BTreeMap::new();
    let mut out = BTreeMap::new();
    for e in events {
        let Some(turn) = &e.turn else { continue };
        match &e.event {
            Event::TurnStart(t) => {
                by_person.insert(turn.clone(), t.cause == Cause::User);
            }
            Event::User(u) if by_person.get(turn) == Some(&true) => {
                let text = texts(&u.content);
                if !text.is_empty() {
                    out.entry(turn.clone()).or_insert(text);
                }
            }
            _ => {}
        }
    }
    out
}

/// The carried part's text: [`CARRIED_HEAD`], then for each turn of
/// `carry` (in log order) a blank line and the turn's typed text. `None`
/// when `carry` is empty or no named turn holds typed text.
pub fn carried_text(events: &[SessionEvent], carry: &[TurnId]) -> Option<String> {
    if carry.is_empty() {
        return None;
    }
    let typed = typed(events);
    let mut seen = Vec::new();
    for e in events {
        let Some(turn) = &e.turn else { continue };
        if matches!(e.event, Event::TurnStart(_)) && carry.contains(turn) {
            seen.extend(typed.get(turn));
        }
    }
    if seen.is_empty() {
        return None;
    }
    let mut out = CARRIED_HEAD.to_owned();
    for text in seen {
        out.push_str("\n\n");
        out.push_str(text);
    }
    Some(out)
}

/// Which summarised turns carry their typed text: walk `turns` newest
/// first, adding a turn while the running sum of the estimates of their
/// typed text stays at or under `allowance`; stop at the first that does
/// not fit. Turns no person's message opened, and turns with no typed
/// text, are skipped and do not stop the walk. The result is in log
/// order.
pub fn carry_for(
    events: &[SessionEvent],
    turns: &[TurnId],
    allowance: u64,
    rate: Rate,
) -> Vec<TurnId> {
    let typed = typed(events);
    let mut order: Vec<&TurnId> = Vec::new();
    for e in events {
        let Some(turn) = &e.turn else { continue };
        if matches!(e.event, Event::TurnStart(_)) && turns.contains(turn) {
            order.push(turn);
        }
    }
    let mut used = 0;
    let mut out = Vec::new();
    for turn in order.into_iter().rev() {
        let Some(text) = typed.get(turn) else {
            continue;
        };
        used += to_tokens(text_twelfths(text, rate));
        if used > allowance {
            break;
        }
        out.push(turn.clone());
    }
    out.reverse();
    out
}
