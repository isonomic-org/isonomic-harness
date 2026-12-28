// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isonomic memory in the harness (#15).
//!
//! A memory's text lives only in the engine's memory store; a session's
//! log holds `memory_ref` blocks and `memory` events, which name a
//! revision by id, number and salted hash.
//!
//! - [`MemoryStore`]: create and revise (immutable revisions, the last
//!   [`REVISIONS_KEPT`] kept), get by reference, plain-text search within
//!   places, delete with every revision, and list per scope or container.
//!   Every store holds the limits: [`MAX_CHARS`] characters per memory and
//!   [`MAX_PER_SCOPE`] memories per scope.
//! - [`MemoryResolver`]: a reference to its text, with the hash checked,
//!   or [`Resolved::Deleted`] once the revision is gone.
//! - [`salted_hash`]: SHA-256 over a revision's salt and its text.
//! - [`FakeMemoryStore`]: both traits in memory, with deterministic ids
//!   and salts. [`contract`] is the suite every store runs.
//! - [`MemoryKit`]: the memory kit for the host, with the three memory
//!   tools ([`tools`]).
//! - [`block`]: the memories a turn's context carries, in order, within
//!   the hardware profile's budget.
//! - [`sensitive`]: the sensitive categories, the classifier the engine
//!   runs on its local model and a keyword fake, and what counts as an
//!   explicit request to remember.
//! - [`sql`]: the store over a SQL records database the engine
//!   hands in through [`sql::SqlDatabase`].
//!
//! The crate has no I/O: no files, processes or network.

pub mod block;
pub mod contract;
mod fake;
mod kit;
mod salted;
pub mod sensitive;
pub mod sql;

pub use fake::FakeMemoryStore;
pub use harness_core::hash::{sha256, sha256_hex};
pub use kit::MemoryKit;
pub use salted::{reference_hash, salted_hash};

use harness_core::future::BoxFuture;
use harness_core::{MemoryId, MemoryOp, MemoryRef, MemoryScope, Millis, Seq, SessionId};

/// The longest memory, in characters.
pub const MAX_CHARS: usize = 500;
/// The most memories one scope holds (one app's, one agent's, or the
/// user's), over all its containers.
pub const MAX_PER_SCOPE: usize = 2_000;
/// How many revisions of a memory are kept: the latest ones. An older
/// revision is deleted with its salt.
pub const REVISIONS_KEPT: usize = 10;

/// Where a memory lives: a scope, whose it is, and for an app's memory an
/// optional container within it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    /// User, app or agent.
    pub scope: MemoryScope,
    /// The app or agent the memory is private to; empty for the user's.
    pub owner: String,
    /// A part of an app's memory, such as one project.
    pub container: Option<String>,
}

impl Place {
    /// About the user, read by every app granted it.
    pub fn user() -> Self {
        Self {
            scope: MemoryScope::User,
            owner: String::new(),
            container: None,
        }
    }

    /// Private to one app, in one of its containers when given.
    pub fn app(app: &str, container: Option<&str>) -> Self {
        Self {
            scope: MemoryScope::App,
            owner: app.to_owned(),
            container: container.map(str::to_owned),
        }
    }

    /// Private to one agent of one app: the app's preset `agent` (a
    /// preset id has no `/`, so the owner `app/agent` names one agent).
    pub fn agent_of(app: &str, agent: &str) -> Self {
        Self::agent(&format!("{app}/{agent}"))
    }

    /// Whether this is the memory of one of `app`'s agents.
    pub fn is_agent_of(&self, app: &str) -> bool {
        self.scope == MemoryScope::Agent
            && self
                .owner
                .rsplit_once('/')
                .is_some_and(|(owner, agent)| owner == app && !agent.is_empty())
    }

    /// Private to one agent, by its full owner name (see
    /// [`Place::agent_of`]).
    pub fn agent(agent: &str) -> Self {
        Self {
            scope: MemoryScope::Agent,
            owner: agent.to_owned(),
            container: None,
        }
    }

    /// The same scope and owner: the memories the scope limit counts
    /// together.
    pub fn same_scope(&self, other: &Place) -> bool {
        self.scope == other.scope && self.owner == other.owner
    }

    /// Whether a memory at `at` is within this place: the same scope and
    /// owner, and, when this place names a container, that container.
    pub fn holds(&self, at: &Place) -> bool {
        self.same_scope(at) && (self.container.is_none() || self.container == at.container)
    }
}

/// What a memory says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MemoryKind {
    /// Something about the person, in their own terms: "Lives in Porto".
    Fact,
    /// How the person likes things: "Answer briefly". Placed in context
    /// ahead of facts.
    Preference,
    /// A standing instruction: "Always give metric units".
    Instruction,
    /// An agent's own working note, in its own scope.
    Note,
}

impl MemoryKind {
    /// Every kind, in the order the context block places them.
    pub const ALL: [MemoryKind; 4] = [
        MemoryKind::Instruction,
        MemoryKind::Preference,
        MemoryKind::Fact,
        MemoryKind::Note,
    ];

    /// The kind's name: `fact`, `preference`, `instruction` or `note`.
    pub fn as_str(&self) -> &'static str {
        match self {
            MemoryKind::Fact => "fact",
            MemoryKind::Preference => "preference",
            MemoryKind::Instruction => "instruction",
            MemoryKind::Note => "note",
        }
    }

    /// The kind a name stands for.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == name)
    }
}

/// Who wrote a revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    /// The model, through `memory_write`, on the person's words.
    Model,
    /// The person, in Settings, with no model between.
    Person,
}

impl Origin {
    /// `model` or `person`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Origin::Model => "model",
            Origin::Person => "person",
        }
    }

    /// The origin a name stands for.
    pub fn parse(name: &str) -> Option<Self> {
        [Origin::Model, Origin::Person]
            .into_iter()
            .find(|o| o.as_str() == name)
    }
}

/// Where a revision came from: the `user` event whose words are its
/// evidence. A purge of that session keeps the memory; the link then
/// leads nowhere.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Source {
    /// The session.
    pub session: SessionId,
    /// The `user` event.
    pub seq: Seq,
}

/// One revision of a memory, as the store gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Memory {
    /// The revision: id, number and salted hash.
    pub reference: MemoryRef,
    /// Where it lives.
    pub place: Place,
    /// The text.
    pub text: String,
    /// What it says.
    pub kind: MemoryKind,
    /// In a sensitive category (health, money, beliefs and the like):
    /// saved only on the person's explicit request.
    pub sensitive: bool,
    /// Who wrote the revision.
    pub origin: Origin,
    /// The words it came from, for a revision the model wrote.
    pub source: Option<Source>,
    /// When the revision was written.
    pub at: Millis,
    /// The person pinned the memory: always placed in context first. Of
    /// the memory, not the revision.
    pub pinned: bool,
    /// How many times the memory was used (found by a search). Of the
    /// memory, not the revision.
    pub uses: u64,
}

/// A memory to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Write {
    /// Where it goes.
    pub place: Place,
    /// The text: at most [`MAX_CHARS`] characters, not blank.
    pub text: String,
    /// What it says.
    pub kind: MemoryKind,
    /// The memory this one revises, when it does. Without it, a memory in
    /// the same place whose text matches (ignoring case and spacing) is
    /// revised instead of a new one being made.
    pub replaces: Option<MemoryId>,
    /// In a sensitive category.
    pub sensitive: bool,
    /// Who writes it.
    pub origin: Origin,
    /// The words it comes from.
    pub source: Option<Source>,
    /// When it is written.
    pub at: Millis,
}

impl Write {
    /// A fact the person wrote at `place`, new or matching one there: no
    /// revision named, not sensitive, no source.
    pub fn new(place: Place, text: impl Into<String>, at: Millis) -> Self {
        Self {
            place,
            text: text.into(),
            kind: MemoryKind::Fact,
            replaces: None,
            sensitive: false,
            origin: Origin::Person,
            source: None,
            at,
        }
    }
}

/// What a write did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// `created` for a new memory, `revised` for a new revision.
    pub op: MemoryOp,
    /// The revision written.
    pub memory: Memory,
}

/// A store's refusal or failure, readable by a person. It never holds the
/// memory's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryError {
    /// A stable code: see [`errors`].
    pub code: &'static str,
    /// A sentence.
    pub message: String,
}

impl MemoryError {
    /// An error with a code and a sentence.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for MemoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

/// The codes of [`MemoryError`].
pub mod errors {
    /// The text is blank.
    pub const EMPTY: &str = "memory.empty";
    /// The text is over [`MAX_CHARS`](crate::MAX_CHARS) characters.
    pub const TOO_LONG: &str = "memory.too_long";
    /// The scope holds [`MAX_PER_SCOPE`](crate::MAX_PER_SCOPE) memories.
    pub const SCOPE_FULL: &str = "memory.scope_full";
    /// No such memory, or it was deleted (harness-core's code).
    pub use harness_core::kits::memory::memory_errors::NOT_FOUND;
    /// A revision may not move a memory to another place.
    pub const OTHER_PLACE: &str = "memory.other_place";
    /// The place is not one a memory can live in.
    pub const BAD_PLACE: &str = "memory.bad_place";
    /// A reference whose hash is not its revision's.
    pub const HASH_MISMATCH: &str = "memory.hash_mismatch";
    /// The store itself failed.
    pub const BACKEND: &str = "memory.backend";
    /// Every code of this module that is not harness-core's.
    pub const ALL: &[&str] = &[
        EMPTY,
        TOO_LONG,
        SCOPE_FULL,
        OTHER_PLACE,
        BAD_PLACE,
        HASH_MISMATCH,
        BACKEND,
    ];
}

/// The memory store. The engine implements it over its database; the
/// futures name no runtime.
pub trait MemoryStore: Send + Sync {
    /// Create a memory, or a new revision of one: of `replaces`, or of the
    /// memory in the same place whose text matches. A new revision keeps
    /// the memory's id, takes the next number and a new salt, and leaves
    /// the earlier revisions as they were; only the latest
    /// [`REVISIONS_KEPT`] are kept. Refused over the limits.
    ///
    /// A real store draws each revision's salt, at least 16 bytes, from a
    /// secure random source: never derived from the id, the revision
    /// number or the text. The salt is kept with its revision and deleted
    /// with it. [`FakeMemoryStore`] derives its salts from id and revision
    /// so test runs repeat; that is for tests only.
    fn save(&self, write: Write) -> BoxFuture<'_, Result<Saved, MemoryError>>;

    /// The revision a reference names, while it is kept and its hash is
    /// the reference's; `None` otherwise.
    fn get<'a>(&'a self, reference: &'a MemoryRef) -> BoxFuture<'a, Option<Memory>>;

    /// The kept revisions of a memory, oldest first; empty once deleted.
    fn revisions<'a>(&'a self, id: &'a MemoryId) -> BoxFuture<'a, Vec<Memory>>;

    /// The latest revision of every memory within `places` whose text
    /// holds every word of `query`, ignoring case: those with the most
    /// recent revision first, at most `limit`.
    fn search<'a>(
        &'a self,
        query: &'a str,
        places: &'a [Place],
        limit: usize,
    ) -> BoxFuture<'a, Vec<Memory>>;

    /// The latest revision of every memory within `place` (a whole scope,
    /// or one container), oldest memory first.
    fn list<'a>(&'a self, place: &'a Place) -> BoxFuture<'a, Vec<Memory>>;

    /// Delete a memory with every revision and salt. Returns the
    /// revision that was current.
    fn delete<'a>(&'a self, id: &'a MemoryId) -> BoxFuture<'a, Result<MemoryRef, MemoryError>>;

    /// Pin a memory, or unpin it. No new revision.
    fn pin<'a>(&'a self, id: &'a MemoryId, pinned: bool) -> BoxFuture<'a, Result<(), MemoryError>>;

    /// Count one use of each of these memories. Ids that are gone are
    /// passed over.
    fn used<'a>(&'a self, ids: &'a [MemoryId]) -> BoxFuture<'a, ()>;
}

/// A reference's text, for history and replay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    /// The revision's text, whose salted hash is the reference's, and
    /// when the revision was written.
    Text {
        /// The text.
        text: String,
        /// When the revision was written.
        at: Millis,
    },
    /// The revision is gone: the memory was deleted, or the revision is
    /// older than the ones kept.
    Deleted,
}

impl Resolved {
    /// The text, when the revision is kept.
    pub fn text(&self) -> Option<&str> {
        match self {
            Resolved::Text { text, .. } => Some(text),
            Resolved::Deleted => None,
        }
    }
}

/// Turns a `memory_ref` into its text.
pub trait MemoryResolver: Send + Sync {
    /// The text of the revision `reference` names, checked against its
    /// hash. A kept revision whose text and salt do not give the
    /// reference's hash is an error ([`errors::HASH_MISMATCH`]), never
    /// text.
    fn resolve<'a>(
        &'a self,
        reference: &'a MemoryRef,
    ) -> BoxFuture<'a, Result<Resolved, MemoryError>>;
}

/// The check every resolver makes: `text` with `salt` must give the
/// reference's hash. The revision was written `at`.
pub fn checked(
    reference: &MemoryRef,
    salt: &[u8],
    text: &str,
    at: Millis,
) -> Result<Resolved, MemoryError> {
    if salted_hash(salt, text) == reference.hash {
        return Ok(Resolved::Text {
            text: text.to_owned(),
            at,
        });
    }
    Err(MemoryError::new(
        errors::HASH_MISMATCH,
        format!(
            "Revision {} of {} does not match its hash.",
            reference.revision, reference.id
        ),
    ))
}

/// The limits on a write's text, as every store applies them. The
/// refusal never quotes the text.
pub fn check_text(text: &str) -> Result<(), MemoryError> {
    if text.trim().is_empty() {
        return Err(MemoryError::new(errors::EMPTY, "A memory needs some text."));
    }
    let chars = text.chars().count();
    if chars > MAX_CHARS {
        let msg = format!("A memory is at most {MAX_CHARS} characters; this one is {chars}.");
        return Err(MemoryError::new(errors::TOO_LONG, msg));
    }
    Ok(())
}

/// The form two texts are compared in for a match: lowercase, with runs
/// of spacing as one space and none at the ends.
pub fn normalized(text: &str) -> String {
    let lower = text.to_lowercase();
    lower.split_whitespace().collect::<Vec<_>>().join(" ")
}
