// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The knowledge base tools, over [`KnowledgeBase`], the engine's
//! knowledge base service for an owner app:
//!
//! - `kb_search` finds documents by plain words, with a snippet each;
//! - `kb_read` reads a document's Markdown shadow, as much as fits;
//! - `kb_write` creates a document from Markdown, or replaces one's text.
//!
//! A document's own form is the engine's; the tools only ever see and
//! write its Markdown shadow. Every document carries a version, and an
//! update names the version it was written over (`base_version`), so a
//! change the person made since the model read the document is never
//! overwritten: the service refuses it with [`codes::CONFLICT`].
//!
//! [`MemoryKb`] is the fake and [`contract`] is the suite every
//! implementation passes; the engine's service runs it too.

pub mod contract;
mod memory;
mod tools;

pub use memory::MemoryKb;
pub use tools::{kb_tools, ReadDoc, SearchDocs, WriteDoc, MAX_HITS, RESULT_CAP};

use crate::services::ServiceError;
use harness_core::future::BoxFuture;
use harness_core::{AppId, CallId, SessionId};

/// The `kb.*` error codes.
pub mod codes {
    /// No such document for this owner.
    pub const NOT_FOUND: &str = "kb.not_found";
    /// The document changed since `base_version`.
    pub const CONFLICT: &str = "kb.conflict";
    /// The input does not make a valid call or document.
    pub const INPUT: &str = "kb.input";
    /// The service refuses this owner the act.
    pub const DENIED: &str = "kb.denied";
}

/// A search hit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocHit {
    /// The document's id.
    pub doc: String,
    /// Its title.
    pub title: String,
    /// A short passage of its Markdown shadow around the match.
    pub snippet: String,
    /// Its current version.
    pub version: u64,
}

/// A document as the tools see it: its Markdown shadow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocShadow {
    /// The document's id.
    pub doc: String,
    /// Its title.
    pub title: String,
    /// Its current version, from 1.
    pub version: u64,
    /// Its whole text, as Markdown.
    pub markdown: String,
}

/// A create (`doc` is `None`) or an update of a whole document's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocWrite {
    /// The session writing.
    pub session: SessionId,
    /// The call writing, so the engine can tie the change to it.
    pub call: CallId,
    /// The document to update; `None` creates one.
    pub doc: Option<String>,
    /// The title: required to create; on an update, `None` keeps it.
    pub title: Option<String>,
    /// The whole new text, as Markdown.
    pub markdown: String,
    /// For an update, the version the text was written over.
    pub base_version: Option<u64>,
}

/// What a write made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocRef {
    /// The document's id.
    pub doc: String,
    /// Its title now.
    pub title: String,
    /// Its version now.
    pub version: u64,
    /// The write created it.
    pub created: bool,
}

/// A result from the service.
pub type KbResult<T> = Result<T, ServiceError>;

/// The engine's knowledge base, per owner app. Failures use the
/// [`codes`]; their messages are read by the model.
pub trait KnowledgeBase: Send + Sync {
    /// Whether the tools are worth offering a new session of `owner`
    /// (false when it has no knowledge base). Answered without waiting.
    /// Yes by default.
    fn offered(&self, _owner: &AppId) -> bool {
        true
    }
    /// Up to `limit` documents matching `query`, best first.
    fn search(
        &self,
        owner: &AppId,
        query: &str,
        limit: usize,
    ) -> BoxFuture<'_, KbResult<Vec<DocHit>>>;
    /// A document's Markdown shadow.
    fn read(&self, owner: &AppId, doc: &str) -> BoxFuture<'_, KbResult<DocShadow>>;
    /// Create a document or replace its text. An update whose
    /// `base_version` is not the current version is [`codes::CONFLICT`];
    /// one without a `base_version` is [`codes::INPUT`].
    fn write(&self, owner: &AppId, write: DocWrite) -> BoxFuture<'_, KbResult<DocRef>>;
}
