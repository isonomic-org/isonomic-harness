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
//! 3. The evidence rule: a write names a `user` event of this session and
//!    a span of the person's words that occurs in it and shares a word
//!    with the memory's text. Only an agent's own note, in its own scope,
//!    needs none.
//! 4. The never-store detectors ([`crate::never_store`]).
//! 5. Once untrusted content is in the session, a change asks the person
//!    first ([`asks`]); an unclear answer is a denial.
//! 6. The size and count limits, which the store holds.
//!
//! The loop runs 1 to 4 before it asks, so a change that would be refused
//! is never put to the person; the host runs them all again when the tool
//! runs, with what only it knows (the sensitive categories and whether the
//! session read memory it may not change).

use crate::never_store;
use crate::Flags;
use harness_core::*;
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
    /// Memory is off for this session, or the tool is not offered.
    pub const OFF: &str = "memory.off";
    /// The input is not a memory change.
    pub const INPUT: &str = "memory.input";
    /// The session may not write that place.
    pub const SCOPE: &str = "memory.scope";
    /// The evidence is missing or not the person's words.
    pub const NO_EVIDENCE: &str = "memory.no_evidence";
    /// A sensitive memory needs the person's explicit request.
    pub const SENSITIVE: &str = "memory.sensitive";
    /// The session read memory it may not change: it writes none.
    pub const READ_SHARED: &str = "memory.read_shared";
    /// Every code of this module.
    pub const ALL: &[&str] = &[OFF, INPUT, SCOPE, NO_EVIDENCE, SENSITIVE, READ_SHARED];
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

/// The person's words a write rests on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// The `user` event.
    pub seq: Seq,
    /// Words copied from it.
    pub span: String,
}

/// A write, read from the tool's input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteRequest {
    /// The text.
    pub text: String,
    /// What it says.
    pub kind: MemoryKind,
    /// Where it goes.
    pub place: Place,
    /// The memory it revises.
    pub replaces: Option<MemoryId>,
    /// The person's words it rests on.
    pub evidence: Option<Evidence>,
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

/// The place a write names: its `scope` (the user's when left out), and
/// for app scope the session's app and a container.
fn place(input: &Value, access: &MemoryAccess) -> Result<Place, Refusal> {
    let container = text(input, "container").map(str::to_owned);
    match text(input, "scope").unwrap_or("user") {
        "user" if container.is_none() => Ok(Place::user()),
        "app" => {
            let container = container.or_else(|| access.container.clone());
            Ok(Place::app(access.app.as_str(), container.as_deref()))
        }
        "agent" if container.is_none() => match &access.agent {
            Some(a) => Ok(Place::agent(a)),
            None => Err(refuse(codes::SCOPE, "This session is not an agent.")),
        },
        "user" | "agent" => Err(refuse(
            codes::INPUT,
            "Only app memory has containers; leave container out.",
        )),
        _ => Err(refuse(codes::INPUT, "scope is user, app or agent.")),
    }
}

fn evidence(input: &Value) -> Option<Evidence> {
    let e = input.get("evidence")?;
    let seq = match e.get("seq")? {
        Value::Number(Number::Unsigned(n)) => *n,
        _ => return None,
    };
    let span = e.get("span").and_then(Value::as_str)?.trim();
    (!span.is_empty()).then(|| Evidence {
        seq,
        span: span.to_owned(),
    })
}

/// Checks 1 and 2: the call as a change this session may make.
pub fn read_change(tool: &str, input: &Value, access: &MemoryAccess) -> Result<Change, Refusal> {
    if !changes(tool) || !access.tools.iter().any(|t| t == tool) {
        return Err(refuse(codes::OFF, "Memory is off for this session."));
    }
    if tool == FORGET {
        let id = text(input, "memory_id")
            .ok_or_else(|| refuse(codes::INPUT, "memory_id names the memory to forget."))?;
        if access.write.is_empty() {
            let msg = "This session may not change memory.";
            return Err(refuse(codes::SCOPE, msg));
        }
        return Ok(Change::Forget(MemoryId::from(id)));
    }
    let body = text(input, "text").ok_or_else(|| refuse(codes::INPUT, "text is the memory."))?;
    let kind = match text(input, "kind") {
        None => MemoryKind::Fact,
        Some(k) => MemoryKind::parse(k).ok_or_else(|| {
            refuse(
                codes::INPUT,
                "kind is fact, preference, instruction or note.",
            )
        })?,
    };
    let place = place(input, access)?;
    if !access.writes(&place) {
        let msg = match place.scope {
            MemoryScope::User => "This session may not save memory about the user.",
            MemoryScope::Agent => "This session may not save the agent's notes.",
            _ => "This session may not save this app's memory.",
        };
        return Err(refuse(codes::SCOPE, msg));
    }
    if kind == MemoryKind::Note && place.scope != MemoryScope::Agent {
        let msg = "A note is an agent's own; save it with scope agent.";
        return Err(refuse(codes::INPUT, msg));
    }
    let replaces = text(input, "replaces").map(MemoryId::from);
    Ok(Change::Write(WriteRequest {
        text: body.to_owned(),
        kind,
        place,
        replaces,
        evidence: evidence(input),
    }))
}

/// One line per run of spacing, lowercase: how a span is matched.
fn plain(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The text of a `user` event's blocks.
fn words(content: &[Block]) -> String {
    let texts = content.iter().filter_map(|b| match b {
        Block::Text { text } => Some(text.as_str()),
        _ => None,
    });
    texts.collect::<Vec<_>>().join("\n")
}

/// Check 3, the evidence rule: the `user` event of `session` the write
/// names, and the span in it. Returns the event's seq; `None` for an
/// agent's note, which needs no evidence.
pub fn check_evidence(
    write: &WriteRequest,
    session: &SessionId,
    events: &[SessionEvent],
) -> Result<Option<Seq>, Refusal> {
    let note = write.kind == MemoryKind::Note && write.place.scope == MemoryScope::Agent;
    let Some(e) = &write.evidence else {
        if note {
            return Ok(None);
        }
        let msg = "A memory needs evidence: the seq of the person's message and the words in it that say this.";
        return Err(refuse(codes::NO_EVIDENCE, msg));
    };
    let user = events.iter().find_map(|ev| match &ev.event {
        Event::User(u) if ev.seq == e.seq && &ev.session == session => Some(u),
        _ => None,
    });
    let Some(user) = user else {
        let msg = format!(
            "Event {} is not a message the person sent in this chat.",
            e.seq
        );
        return Err(refuse(codes::NO_EVIDENCE, msg));
    };
    if !plain(&words(&user.content)).contains(&plain(&e.span)) {
        let msg = format!(
            "The evidence span is not in message {}: copy the person's words exactly.",
            e.seq
        );
        return Err(refuse(codes::NO_EVIDENCE, msg));
    }
    if !ties(&e.span, &write.text) {
        let msg = "The evidence span must hold a word the memory says: cite the person's words that say this, not a word or two from elsewhere.";
        return Err(refuse(codes::NO_EVIDENCE, msg));
    }
    Ok(Some(e.seq))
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

/// Check 4: the never-store detectors on a write's text.
pub fn check_never_store(text: &str) -> Result<(), Refusal> {
    never_store::check(text).map_err(|r| refuse(never_store::CODE, r.message))
}

/// Checks 1 to 4 on a call, in order.
pub fn precheck(
    tool: &str,
    input: &Value,
    access: &MemoryAccess,
    session: &SessionId,
    events: &[SessionEvent],
) -> Result<Change, Refusal> {
    let change = read_change(tool, input, access)?;
    if let Change::Write(w) = &change {
        check_evidence(w, session, events)?;
        check_never_store(&w.text)?;
    }
    Ok(change)
}

/// Check 5: whether a change asks the person first. Once untrusted content
/// has entered the session, it does, under the three-flag rule: memory
/// outlives the session, so a change is judged as an outward act.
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
