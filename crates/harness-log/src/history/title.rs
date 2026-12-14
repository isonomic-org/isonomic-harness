// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The title step's messages and the heuristic title.

use super::{in_reply, purposes, texts};
use crate::model::*;
use harness_core::*;

/// The heuristic title: the first prompt's opening words (at most eight).
pub fn heuristic_title(events: &[SessionEvent]) -> String {
    let first = events.iter().find_map(|e| match &e.event {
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

pub(super) fn title_messages(prefix: &[SessionEvent]) -> Vec<Message> {
    let purposes = purposes(prefix);
    let first_user = prefix.iter().find_map(|e| match &e.event {
        Event::User(u) => Some(texts(&u.content)),
        _ => None,
    });
    let first_reply = prefix.iter().find_map(|e| match &e.event {
        Event::Assistant(a) if in_reply(e, &purposes) => Some(texts(&a.content)),
        _ => None,
    });
    let mut out = Vec::new();
    for (role, text) in [(Role::User, first_user), (Role::Assistant, first_reply)] {
        if let Some(text) = text {
            out.push(Message {
                role,
                content: vec![Part::Text { text }],
            });
        }
    }
    out
}
