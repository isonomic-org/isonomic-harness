// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the store keeps: where a memory lives, what it says, who wrote
//! it and from what, and the store's refusals.

use harness_core::{MemoryId, MemoryOp, MemoryRef, MemoryScope, Millis, Seq, SessionId};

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
    /// How many times the memory was used (placed in a block or found by
    /// a search). Of the memory, not the revision.
    pub uses: u64,
    /// When it was last used; when it was made, until then. Of the
    /// memory, not the revision.
    pub used: Millis,
    /// Written by the agent while its session held untrusted content
    /// and not approved by the person: never placed in a block.
    pub tainted: bool,
}

impl Memory {
    /// Its reference.
    pub fn reference(&self) -> MemoryRef {
        self.reference.clone()
    }
}

/// A memory to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Write {
    /// Where it goes.
    pub place: Place,
    /// The text: one line of 1 to [`TEXT_MAX`](crate::TEXT_MAX) bytes.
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
    /// Written under the untrusted flag without the person's approval.
    pub tainted: bool,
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
            tainted: false,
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
    /// The text is over [`TEXT_MAX`](crate::TEXT_MAX) bytes, or not one
    /// line.
    pub const TOO_LONG: &str = "memory.too_long";
    /// The scope held its most memories: superseded by the harness's
    /// `memory.full`, which a full shelf now answers.
    #[deprecated(note = "a full shelf is harness_core's memory.full")]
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
        OTHER_PLACE,
        BAD_PLACE,
        HASH_MISMATCH,
        BACKEND,
    ];
}
