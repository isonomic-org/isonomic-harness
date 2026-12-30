// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory rules, pure. The host checks every memory change against
//! them in this order, and each failure is a readable result:
//!
//! 1. Memory is on, the app holds the grant, and the session offers the
//!    tool ([`MemoryAccess::tools`]).
//! 2. The place is one this session may write ([`MemoryAccess::write`]):
//!    autonomous and delegated sessions never write the user's or the
//!    app's memory.
//! 3. The never-store detectors ([`crate::never_store`]), on the text and
//!    then the quote.
//! 4. The evidence rule: the quote, folded, is in one of the person's own
//!    messages in this session and shares a word with the memory's text.
//!    Only an agent's own note needs none.
//! 5. Once untrusted content is in the session, a change of the person's
//!    memory asks the person first ([`asks`]); an unclear answer is a
//!    denial.
//! 6. The size and count limits, which the store holds.
//!
//! The loop runs 1 to 4 before it asks, so a change that would be refused
//! is never put to the person; the host runs them all again when the tool
//! runs, with what only it knows (the sensitive categories and whether the
//! session read memory it may not change).

use crate::never_store;
use crate::Flags;
use harness_core::text::shows;
use harness_core::*;
use harness_memory::evidence::{find_evidence, said, Said};
use harness_memory::ops::{check_line, one_line};
use harness_memory::{MemoryKind, Place};

/// `memory_search`: find memories.
pub const SEARCH: &str = "memory_search";
/// `memory_write`: save a memory, or a new revision of one.
pub const WRITE: &str = "memory_write";
/// `memory_forget`: delete a memory with every revision.
pub const FORGET: &str = "memory_forget";
/// The three memory tools, in the order they are offered.
pub const TOOLS: [&str; 3] = [SEARCH, WRITE, FORGET];

/// Whether `tool` changes memory.
pub fn changes(tool: &str) -> bool {
    tool == WRITE || tool == FORGET
}

/// The codes of a memory refusal.
pub mod codes {
    pub use harness_core::kits::memory::memory_errors::{INVALID as INPUT, NO_EVIDENCE, OFF};
    /// The session may not write that place.
    pub const SCOPE: &str = "memory.scope";
    /// A sensitive memory needs the person's explicit request.
    pub const SENSITIVE: &str = "memory.sensitive";
    /// The session read memory it may not change: it writes none.
    pub const READ_SHARED: &str = "memory.read_shared";
    /// Every code of this module that is not harness-core's.
    pub const ALL: &[&str] = &[SCOPE, SENSITIVE, READ_SHARED];
}

/// What one session may do with memory, set by the host when the session
/// starts. The default is no memory at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryAccess {
    /// The session's owner app.
    pub app: AppId,
    /// The app's container the session works in (a project), if any: an
    /// app-scope write with no container of its own goes there.
    pub container: Option<String>,
    /// The agent the session is, for agent scope.
    pub agent: Option<String>,
    /// The places the session reads, in order.
    pub read: Vec<Place>,
    /// The places the session may write; a subset of `read`.
    pub write: Vec<Place>,
    /// The memory tools the session is offered.
    pub tools: Vec<String>,
    /// The most results one search gives.
    pub search_limit: usize,
}

impl Default for MemoryAccess {
    fn default() -> Self {
        Self {
            app: AppId::from(""),
            container: None,
            agent: None,
            read: Vec::new(),
            write: Vec::new(),
            tools: Vec::new(),
            search_limit: 0,
        }
    }
}

impl MemoryAccess {
    /// Whether the session may write at `place`.
    pub fn writes(&self, place: &Place) -> bool {
        self.write.iter().any(|w| w.holds(place))
    }

    /// Whether the session reads `place`.
    pub fn reads(&self, place: &Place) -> bool {
        self.read.iter().any(|r| r.holds(place))
    }
}

/// A refusal: a stable code and a sentence that never quotes the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// One of [`codes`], or [`never_store::CODE`].
    pub code: &'static str,
    /// A sentence.
    pub message: String,
}

fn refuse(code: &'static str, message: impl Into<String>) -> Refusal {
    Refusal {
        code,
        message: message.into(),
    }
}

/// A write, read from the tool's input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteRequest {
    /// The text, as one line.
    pub text: String,
    /// What it says: a fact, or for scope `agent` a note.
    pub kind: MemoryKind,
    /// Where it goes.
    pub place: Place,
    /// The memory it revises.
    pub replaces: Option<MemoryId>,
    /// The person's words it rests on; ignored for scope `agent`.
    pub quote: Option<String>,
}

/// A memory change, read from a tool call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// `memory_write`.
    Write(WriteRequest),
    /// `memory_forget`.
    Forget(MemoryId),
}

fn text<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// The place a write names: its `scope` (the user's when left out or
/// blank); app scope goes to the session's app and container.
fn place(input: &Value, access: &MemoryAccess) -> Result<Place, Refusal> {
    match text(input, "scope").unwrap_or("user") {
        "user" => Ok(Place::user()),
        "app" => Ok(Place::app(access.app.as_str(), access.container.as_deref())),
        "agent" => match &access.agent {
            Some(a) => Ok(Place::agent(a)),
            None => Err(refuse(codes::SCOPE, "This session is not an agent.")),
        },
        _ => Err(refuse(codes::INPUT, "scope is user, app or agent.")),
    }
}

/// The refusal of a text or quote holding characters that do not show.
pub const HIDDEN: &str = "Not saved: the text holds characters that do not show.";

/// Checks 1 and 2: the call as a change this session may make, with the
/// text as one line of 1 to 400 bytes that shows every character.
pub fn read_change(tool: &str, input: &Value, access: &MemoryAccess) -> Result<Change, Refusal> {
    if !changes(tool) || !access.tools.iter().any(|t| t == tool) {
        return Err(refuse(codes::OFF, "Memory is off here. Go on without it."));
    }
    if tool == FORGET {
        let id = text(input, "id").unwrap_or_default();
        if access.write.is_empty() {
            let msg = "This session may not change memory.";
            return Err(refuse(codes::SCOPE, msg));
        }
        return Ok(Change::Forget(MemoryId::from(id)));
    }
    let raw = input.get("text").and_then(Value::as_str).unwrap_or("");
    let body = one_line(raw);
    check_line(&body).map_err(|r| refuse(r.code, r.text))?;
    let place = place(input, access)?;
    let quote = input
        .get("quote")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if !body.chars().all(shows) || !quote.as_deref().unwrap_or("").chars().all(shows) {
        return Err(refuse(codes::INPUT, HIDDEN));
    }
    if !access.writes(&place) {
        let msg = match place.scope {
            MemoryScope::User => "This session may not save memory about the user.",
            MemoryScope::Agent => "This session may not save the agent's notes.",
            _ => "This session may not save this app's memory.",
        };
        return Err(refuse(codes::SCOPE, msg));
    }
    let kind = match place.scope {
        MemoryScope::Agent => MemoryKind::Note,
        _ => MemoryKind::Fact,
    };
    Ok(Change::Write(WriteRequest {
        text: body,
        kind,
        place,
        replaces: text(input, "replaces").map(MemoryId::from),
        quote,
    }))
}

/// The refusal of a quote that is not the person's words.
pub const NO_QUOTE: &str = "Not saved: quote must be the person's own words in this conversation, 8 to 200 bytes, copied exactly.";

/// Check 3, the evidence rule, on the person's messages (`said` of the
/// session's log): the newest that holds the folded quote, and the quote
/// sharing a word with the text. `None` for an agent's note, which needs
/// no quote.
pub fn check_quote(write: &WriteRequest, said: &[Said]) -> Result<Option<Seq>, Refusal> {
    if write.place.scope == MemoryScope::Agent {
        return Ok(None);
    }
    let no = || refuse(codes::NO_EVIDENCE, NO_QUOTE);
    let quote = write.quote.as_deref().ok_or_else(no)?;
    let seq = find_evidence(said, quote).ok_or_else(no)?;
    if !ties(quote, &write.text) {
        let msg = "Not saved: the quote must hold a word the memory says; cite the person's words that say this.";
        return Err(refuse(codes::NO_EVIDENCE, msg));
    }
    Ok(Some(seq))
}

/// Check 3 over a log: [`check_quote`] on the person's messages of
/// `session` in `events`.
pub fn check_evidence(
    write: &WriteRequest,
    session: &SessionId,
    events: &[SessionEvent],
) -> Result<Option<Seq>, Refusal> {
    check_quote(write, &said(&of_session(session, events)))
}

/// The events of one session.
fn of_session(session: &SessionId, events: &[SessionEvent]) -> Vec<SessionEvent> {
    events
        .iter()
        .filter(|e| &e.session == session)
        .cloned()
        .collect()
}

/// The person's words a write rested on before the tool took `quote`.
#[deprecated(note = "memory_write takes the person's words as quote")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// The `user` event.
    pub seq: Seq,
    /// Words copied from it.
    pub span: String,
}

/// Words too common to tie a span to a memory: a span that holds only
/// these, or only words of one or two letters, ties to nothing.
const COMMON: &[&str] = &[
    "about", "all", "also", "and", "any", "are", "been", "but", "can", "could", "did", "does",
    "for", "from", "get", "got", "had", "has", "have", "her", "him", "his", "how", "into", "its",
    "just", "keep", "know", "let", "like", "may", "mind", "not", "note", "now", "our", "out",
    "please", "remember", "save", "she", "should", "than", "that", "the", "their", "them", "then",
    "there", "they", "this", "too", "very", "want", "was", "way", "were", "what", "when", "who",
    "why", "will", "with", "would", "yes", "you", "your",
];

/// The words of `s`, lowercase: runs of letters and digits.
fn tokens(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether the span holds a word the memory's text says too: a word of
/// three letters or more, not a common one, whose first four letters
/// begin a word of the text (so "meets" ties to "meeting"). A word in a
/// script written without spaces ties when the text holds its first four
/// characters anywhere.
fn ties(span: &str, text: &str) -> bool {
    let said = tokens(text);
    tokens(span)
        .iter()
        .filter(|w| w.chars().count() >= 3 && !COMMON.contains(&w.as_str()))
        .any(|w| {
            let stem: String = w.chars().take(4).collect();
            if w.is_ascii() {
                said.iter().any(|t| t.starts_with(&stem))
            } else {
                said.iter().any(|t| t.contains(&stem))
            }
        })
}

/// Check 4: the never-store detectors on a text.
pub fn check_never_store(text: &str) -> Result<(), Refusal> {
    never_store::check(text).map_err(|r| refuse(never_store::CODE, r.message))
}

/// Check 4 on a write: its text, then its quote.
pub fn check_write(write: &WriteRequest) -> Result<(), Refusal> {
    check_never_store(&write.text)?;
    check_never_store(write.quote.as_deref().unwrap_or(""))
}

/// Checks 1 to 4 on a call of `session`, in order: the never-store
/// detectors before the evidence, so a secret in a quote is named as
/// such.
pub fn precheck(
    tool: &str,
    input: &Value,
    access: &MemoryAccess,
    session: &SessionId,
    events: &[SessionEvent],
) -> Result<Change, Refusal> {
    let change = read_change(tool, input, access)?;
    if let Change::Write(w) = &change {
        check_write(w)?;
        check_evidence(w, session, events)?;
    }
    Ok(change)
}

/// Check 5: whether a change asks the person first. Once untrusted content
/// has entered the session, a write to the person's memory and every
/// forget do, kept once and never remembered: memory outlives the session.
/// The agent's own notes are written unasked and stored tainted.
pub fn asks_for(flags: &Flags, change: &Change) -> bool {
    let note = matches!(change, Change::Write(w) if w.place.scope == MemoryScope::Agent);
    flags.untrusted && !note
}

/// Check 5 as it was: every change asks once untrusted content is in.
#[deprecated(note = "use asks_for: an agent's own note no longer asks")]
pub fn asks(flags: &Flags) -> bool {
    flags.untrusted
}

/// The places a session of `class` may write, from those it may read: an
/// interactive session writes them all; autonomous and delegated sessions
/// write only agent scope.
pub fn writable(class: &SessionClass, read: &[Place]) -> Vec<Place> {
    let all = *class == SessionClass::Interactive;
    read.iter()
        .filter(|p| all || p.scope == MemoryScope::Agent)
        .cloned()
        .collect()
}
