// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A search over stored sessions: the query, its hits and the lines of
//! one session, as the session store and the `session_search` tool share
//! them.

use crate::ids::{AppId, Millis, Seq, SessionId};

/// Who said a searchable line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaker {
    /// The person.
    You,
    /// The assistant's reply.
    Assistant,
}

impl Speaker {
    /// `you` or `assistant`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Speaker::You => "you",
            Speaker::Assistant => "assistant",
        }
    }
}

/// The longest passage of a hit, in bytes.
pub const PASSAGE: u32 = 300;
/// The longest passage of a hit within one session, in bytes.
pub const PASSAGE_WITHIN: u32 = 600;

/// A search over one owner's stored sessions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionQuery {
    /// Only this app's sessions; `None` (the shell) searches every app.
    pub owner: Option<AppId>,
    /// Folded words; every one must occur in one event's text. Empty
    /// lists the most recent conversations.
    pub words: Vec<String>,
    /// Only this session, every match in log order.
    pub within: Option<SessionId>,
    /// With `within`: only events before this seq.
    pub before: Option<Seq>,
    /// Never this session (the caller's own).
    pub skip: Option<SessionId>,
    /// The longest passage, in bytes: 300, or 600 with `within`.
    pub passage: u32,
    /// The most hits; 0 means 5 (200 with `within`).
    pub limit: u32,
    /// From a previous answer's `next`.
    pub cursor: Option<String>,
}

/// One match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionHit {
    /// The session that holds it.
    pub session: SessionId,
    /// Its owner app.
    pub app: AppId,
    /// Its title.
    pub title: Option<String>,
    /// When the session last changed.
    pub updated_at: Millis,
    /// The matching event; 0 for a recent-list row.
    pub seq: Seq,
    /// When the event was written.
    pub at: Millis,
    /// Who said it.
    pub speaker: Speaker,
    /// The passage; empty for a recent-list row.
    pub passage: String,
    /// The session held untrusted content at or before the hit.
    pub untrusted: bool,
}

/// A search answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionHits {
    /// The hits, newest conversation first, or in log order with `within`.
    pub hits: Vec<SessionHit>,
    /// More exist; the cursor for the next page.
    pub next: Option<String>,
}

/// One searchable message of a session, for reading it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionLine {
    /// The event.
    pub seq: Seq,
    /// When it was written.
    pub at: Millis,
    /// Who said it.
    pub speaker: Speaker,
    /// Its searchable text.
    pub text: String,
    /// The session held untrusted content at or before this message.
    pub untrusted: bool,
}
