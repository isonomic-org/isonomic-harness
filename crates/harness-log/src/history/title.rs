// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The title step's messages and the heuristic title.

use super::{clip, in_reply, purposes, texts};
use crate::model::*;
use harness_core::*;
use std::collections::BTreeSet;

/// The heuristic title: the first prompt's opening words (at most eight).
pub fn heuristic_title(events: &[SessionEvent]) -> String {
    let first = titled_by(events).find_map(|e| match &e.event {
        Event::User(u) => Some(texts(&u.content)),
        _ => None,
    });
    let words: Vec<&str> = first
        .as_deref()
        .unwrap_or("")
        .split_whitespace()
        .take(8)
        .collect();
    let title = words.join(" ");
    let title = Title::tidy(&title);
    title
        .trim_end_matches(|c: char| c.is_ascii_punctuation())
        .trim_end()
        .to_owned()
}

/// The events a title may be taken from: a turn marked fresh (a
/// dictation's clean-up) holds no prompt of the person's, so none of it
/// names the session.
fn titled_by(events: &[SessionEvent]) -> impl Iterator<Item = &SessionEvent> {
    let fresh: BTreeSet<&TurnId> = events
        .iter()
        .filter(|e| matches!(&e.event, Event::TurnStart(t) if t.fresh))
        .filter_map(|e| e.turn.as_ref())
        .collect();
    events
        .iter()
        .filter(move |e| e.turn.as_ref().is_none_or(|t| !fresh.contains(t)))
}

pub(super) fn title_messages(prefix: &[SessionEvent]) -> Vec<Message> {
    let purposes = purposes(prefix);
    let first_user = titled_by(prefix).find_map(|e| match &e.event {
        Event::User(u) => Some(texts(&u.content)),
        _ => None,
    });
    let first_reply = titled_by(prefix).find_map(|e| match &e.event {
        Event::Assistant(a) if in_reply(e, &purposes) => Some(texts(&a.content)),
        _ => None,
    });
    let mut out = Vec::new();
    // The openings are enough for a title, and keep the request short.
    let parts = [
        (Role::User, first_user, runtime::TITLE_USER_BYTES),
        (Role::Assistant, first_reply, runtime::TITLE_REPLY_BYTES),
    ];
    for (role, text, max) in parts {
        if let Some(text) = text {
            let text = clip(&text, max).to_owned();
            out.push(Message {
                role,
                content: vec![Part::Text { text }],
            });
        }
    }
    out
}
