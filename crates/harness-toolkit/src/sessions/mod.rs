// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `session_search`: the app's earlier conversations (rules MEM-17 and
//! MEM-18). One tool, four shapes by which of `query` and `session` are
//! given: find conversations, read the matches of one, read the start
//! and end of one, or list the recent ones. `session: "this"` reads the
//! calling conversation before the open turn, which is the way back to
//! text a compaction removed.
//!
//! The owner is always the calling session's app, never an argument, and
//! the calling session is never a hit. Only the person's messages and the
//! replies' text are searched (`harness_log::search`). The tool never
//! writes; its result reads private data, and carries `untrusted` when a
//! hit came from a conversation that had read outside content.

pub mod fake;
pub mod format;

use harness_core::access::{Access, Scope};
use harness_core::future::BoxFuture;
use harness_core::kits::memory::{memory_spec, sessions_errors as codes, SESSIONS, SESSION_SEARCH};
use harness_core::search::PASSAGE_WITHIN;
use harness_core::search::{SessionHit, SessionHits, SessionLine, SessionQuery, PASSAGE};
use harness_core::text::words;
use harness_core::*;
use harness_tools::{Tool, ToolCtx, ToolDone, ToolOutput};
use std::sync::Arc;

pub use fake::FakeSessions;

/// The most words of a query that are used.
pub const QUERY_WORDS: usize = 8;
/// The longest query, in bytes.
pub const QUERY_MAX: usize = 200;
/// The smallest result cap the tool works under.
pub const CAP_MIN: usize = 1_024;

/// The stored conversations one app may search. The host implements it
/// over its session store; [`FakeSessions`] is the in-memory version.
pub trait PastSessions: Send + Sync {
    /// The store's search. `Err`: a [`codes`] code.
    fn search<'a>(
        &'a self,
        query: &'a SessionQuery,
    ) -> BoxFuture<'a, Result<SessionHits, &'static str>>;
    /// Title and searchable lines of one of `owner`'s interactive
    /// sessions, before `before`; `None` when it is not one of them.
    fn lines<'a>(
        &'a self,
        owner: &'a AppId,
        session: &'a SessionId,
        before: Option<Seq>,
    ) -> BoxFuture<'a, Option<(Option<String>, Vec<SessionLine>)>>;
    /// The seq of the open turn's start in `session`.
    fn open_turn(&self, session: &SessionId) -> Option<Seq>;
}

/// Which of the four shapes a call has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A query only: find conversations.
    Discovery,
    /// A query and a session: the matches of one.
    Within,
    /// A session only: its first and last messages.
    HeadTail,
    /// Neither: the recent conversations.
    Recent,
}

impl Shape {
    fn as_str(&self) -> &'static str {
        match self {
            Shape::Discovery => "discovery",
            Shape::Within => "within",
            Shape::HeadTail => "head_tail",
            Shape::Recent => "recent",
        }
    }
}

fn field<'a>(input: &'a Value, name: &str) -> Option<&'a str> {
    input
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// By which of `query` and `session` are present and not blank.
pub fn shape(input: &Value) -> Shape {
    match (field(input, "query"), field(input, "session")) {
        (Some(_), None) => Shape::Discovery,
        (Some(_), Some(_)) => Shape::Within,
        (None, Some(_)) => Shape::HeadTail,
        (None, None) => Shape::Recent,
    }
}

/// The folded words of a query, at most [`QUERY_WORDS`]; `Err` with the
/// message when it is over 200 bytes, holds NUL or has no letter or digit.
pub fn query_words(query: &str) -> Result<Vec<String>, String> {
    let bad = || "query is at most 200 bytes and needs a letter or digit.".to_owned();
    if query.len() > QUERY_MAX || query.contains('\0') {
        return Err(bad());
    }
    let mut found = words(query);
    if found.is_empty() {
        return Err(bad());
    }
    found.truncate(QUERY_WORDS);
    Ok(found)
}

/// The tool as a one-tool list, for the memory kit to add to its own.
pub fn sessions_kit(past: Arc<dyn PastSessions>) -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(SessionSearch { past })]
}

/// A result, or the failure that is the call's result.
type Answer<T> = Result<T, Box<ToolDone>>;

const UNKNOWN: &str = "No conversation with that id. Ids come from a session_search result.";

struct SessionSearch {
    past: Arc<dyn PastSessions>,
}

fn none(text: &str) -> ToolDone {
    ToolDone::error(codes::NONE, text)
}

fn slow(code: &'static str) -> ToolDone {
    match code {
        codes::SLOW => ToolDone::error(code, "The search took too long. Try fewer words."),
        _ => ToolDone::error(
            codes::UNAVAILABLE,
            "Earlier conversations cannot be searched here.",
        ),
    }
}

/// An ok result with its meta: the shape, the hits, and `untrusted` when
/// a returned hit carries it.
fn done(text: String, shape: Shape, hits: usize, untrusted: bool) -> ToolDone {
    let mut d = ToolDone::ok(text);
    let mut meta = vec![(
        "sessions",
        Value::object([
            ("shape", Value::from(shape.as_str())),
            ("hits", Value::from(hits as u64)),
        ]),
    )];
    if untrusted {
        meta.push(("untrusted", Value::Bool(true)));
    }
    d.meta = Some(Value::object(meta));
    d
}

/// Which session a call reads: the calling one before its open turn for
/// `this`, or one of the app's, with its title.
struct Target {
    id: SessionId,
    this: bool,
    before: Option<Seq>,
    title: Option<String>,
    lines: Vec<SessionLine>,
}

impl SessionSearch {
    async fn target(&self, input: &Value, cx: &ToolCtx) -> Answer<Target> {
        let named = field(input, "session").unwrap_or("");
        let this = named.eq_ignore_ascii_case("this");
        let (id, before) = match this {
            true => (cx.session.clone(), self.past.open_turn(&cx.session)),
            false => (SessionId::from(named), None),
        };
        match self.past.lines(&cx.app, &id, before).await {
            Some((title, lines)) => Ok(Target {
                id,
                this,
                before,
                title,
                lines,
            }),
            None => Err(Box::new(ToolDone::error(codes::UNKNOWN, UNKNOWN))),
        }
    }

    async fn search(&self, q: SessionQuery) -> Answer<SessionHits> {
        self.past.search(&q).await.map_err(|c| Box::new(slow(c)))
    }

    async fn run(&self, input: &Value, cx: &ToolCtx) -> ToolDone {
        if cx.result_cap.is_some_and(|c| c < CAP_MIN) {
            return slow(codes::UNAVAILABLE);
        }
        let shape = shape(input);
        let words = match field(input, "query").map(query_words) {
            Some(Err(m)) => return ToolDone::error(codes::QUERY, &m),
            Some(Ok(w)) => w,
            None => Vec::new(),
        };
        let owner = Some(cx.app.clone());
        let base = SessionQuery {
            owner,
            words,
            ..SessionQuery::default()
        };
        let r = match shape {
            Shape::Discovery => self.discovery(base, cx).await,
            Shape::Recent => self.recent(base, cx).await,
            Shape::Within => self.within(base, input, cx).await,
            Shape::HeadTail => self.head_tail(input, cx).await,
        };
        r.unwrap_or_else(|d| *d)
    }

    async fn discovery(&self, base: SessionQuery, cx: &ToolCtx) -> Answer<ToolDone> {
        let q = SessionQuery {
            skip: Some(cx.session.clone()),
            passage: PASSAGE,
            limit: format::SHOWN as u32 + 1,
            ..base
        };
        let hits = self.search(q).await?.hits;
        if hits.is_empty() {
            return Err(Box::new(none("No earlier conversation matches.")));
        }
        let shown = &hits[..hits.len().min(format::SHOWN)];
        let untrusted = shown.iter().any(|h| h.untrusted);
        Ok(done(
            format::discovery(&hits),
            Shape::Discovery,
            shown.len(),
            untrusted,
        ))
    }

    async fn recent(&self, base: SessionQuery, cx: &ToolCtx) -> Answer<ToolDone> {
        let q = SessionQuery {
            skip: Some(cx.session.clone()),
            limit: format::SHOWN as u32,
            ..base
        };
        let hits = self.search(q).await?.hits;
        if hits.is_empty() {
            return Err(Box::new(none("No earlier conversations.")));
        }
        Ok(done(
            format::recent(&hits),
            Shape::Recent,
            hits.len(),
            false,
        ))
    }

    async fn within(&self, base: SessionQuery, input: &Value, cx: &ToolCtx) -> Answer<ToolDone> {
        let t = self.target(input, cx).await?;
        let q = SessionQuery {
            within: Some(t.id.clone()),
            before: t.before,
            passage: PASSAGE_WITHIN,
            ..base
        };
        let hits: Vec<SessionHit> = self.search(q).await?.hits;
        if hits.is_empty() {
            return Err(Box::new(none("Nothing in that conversation matches.")));
        }
        let header = match t.this {
            true => "this conversation".to_owned(),
            false => format::header(t.id.as_str(), t.title.as_deref()),
        };
        // Reading `this` never adds `untrusted`: the session already has it.
        let untrusted = !t.this && hits.iter().any(|h| h.untrusted);
        Ok(done(
            format::within(&header, &hits),
            Shape::Within,
            hits.len(),
            untrusted,
        ))
    }

    async fn head_tail(&self, input: &Value, cx: &ToolCtx) -> Answer<ToolDone> {
        let t = self.target(input, cx).await?;
        if t.lines.is_empty() {
            return Err(Box::new(none("That conversation has no messages.")));
        }
        let header = match t.this {
            true => "this conversation".to_owned(),
            false => format::header(t.id.as_str(), t.title.as_deref()),
        };
        let n = t.lines.len();
        // As for `within`: another conversation's text that came after
        // outside content is outside content here too.
        let untrusted = !t.this && t.lines.iter().any(|l| l.untrusted);
        Ok(done(
            format::head_tail(&header, &t.lines),
            Shape::HeadTail,
            n,
            untrusted,
        ))
    }
}

impl Tool for SessionSearch {
    fn spec(&self) -> ToolSpec {
        memory_spec(SESSION_SEARCH).expect("session_search is a memory tool")
    }

    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move { ToolOutput::Done(self.run(input, cx).await) })
    }

    /// The app's earlier conversations: read only, so nothing to grant
    /// beyond the scope itself.
    fn access<'a>(
        &'a self,
        _input: &'a Value,
        _cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        let access = Access {
            scope: Scope {
                kind: ScopeKind::Memory,
                id: SESSIONS.into(),
                label: "Earlier conversations".into(),
            },
            preview: Vec::new(),
            reversible: true,
            remember: Remember::Once,
            confined: true,
            effects: None,
            also: Vec::new(),
            adds: Vec::new(),
            sensitive: false,
        };
        Some(Box::pin(async move { Ok(access) }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_needs_a_word_and_keeps_eight() {
        assert!(query_words("\"*\" -- ??").is_err());
        assert!(query_words(&"a".repeat(201)).is_err());
        assert!(query_words("a\0b").is_err());
        let nine = query_words("one two three four five six seven eight nine").unwrap();
        assert_eq!(nine.len(), 8);
    }
}
