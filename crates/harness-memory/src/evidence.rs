// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The evidence rule: a memory about the person rests on their own words
//! in this conversation. The model quotes them; the harness finds the
//! message that holds the quote, after folding both, and records its seq.
//!
//! Only the person's messages count: the `text` blocks of `user` events
//! in turns the person started. A skill they attached, an attachment, a
//! tool result and a delegated task's input are never searched.

use crate::{QUOTE_MAX, QUOTE_MIN, SAID_BYTES, SAID_KEPT};
use harness_core::text::{fold, prefix};
use harness_core::*;
use std::collections::BTreeMap;

/// One message of the person: its seq and its `text` blocks joined by a
/// line break, cut to [`SAID_BYTES`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// The `user` event.
    pub seq: Seq,
    /// Its text.
    pub text: String,
}

impl Said {
    /// The message of a `user` event, when it holds text.
    pub fn of(seq: Seq, content: &[Block]) -> Option<Self> {
        let texts: Vec<&str> = content
            .iter()
            .filter_map(|b| match b {
                Block::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        let text = texts.join("\n");
        (!text.is_empty()).then(|| Said {
            seq,
            text: prefix(&text, SAID_BYTES).to_owned(),
        })
    }
}

/// The person's messages in `events`: `user` events of turns whose cause
/// is `user`, `text` blocks only; the newest [`SAID_KEPT`].
pub fn said(events: &[SessionEvent]) -> Vec<Said> {
    let mut causes: BTreeMap<&TurnId, &Cause> = BTreeMap::new();
    let mut out = Vec::new();
    for e in events {
        match (&e.event, &e.turn) {
            (Event::TurnStart(t), Some(turn)) => {
                causes.insert(turn, &t.cause);
            }
            (Event::User(u), Some(turn)) if causes.get(turn) == Some(&&Cause::User) => {
                out.extend(Said::of(e.seq, &u.content));
            }
            _ => {}
        }
    }
    keep_newest(&mut out);
    out
}

/// Keep the newest [`SAID_KEPT`] messages.
pub fn keep_newest(said: &mut Vec<Said>) {
    let over = said.len().saturating_sub(SAID_KEPT);
    said.drain(..over);
}

/// The quote as it is compared: folded. `None` when it is under
/// [`QUOTE_MIN`] or over [`QUOTE_MAX`] bytes.
pub fn folded_quote(quote: &str) -> Option<String> {
    let q = fold(quote);
    (QUOTE_MIN..=QUOTE_MAX).contains(&q.len()).then_some(q)
}

/// The seq of the newest message that holds `quote` after folding both;
/// `None` when no message does or the folded quote is under
/// [`QUOTE_MIN`] or over [`QUOTE_MAX`] bytes.
pub fn find_evidence(said: &[Said], quote: &str) -> Option<Seq> {
    let q = folded_quote(quote)?;
    said.iter()
        .rev()
        .find(|s| fold(&s.text).contains(&q))
        .map(|s| s.seq)
}
