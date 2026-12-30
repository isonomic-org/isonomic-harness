// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory kit's tools (`docs/memory.md`): `memory_write` and
//! `session_search` (core), `memory_search` and `memory_forget`, and the
//! codes their results carry. Each acts on scope kind `memory`: the two
//! searches read private data, a write and a forget modify data; the host
//! decides who may read and change memory, and the result's meta says
//! when a search brought untrusted text (`crate::memory::untrusted_result`).

use super::{field, KitSpec};
use crate::kinds::{Concurrency, Effect, ScopeKind};

/// `memory_write`.
pub const WRITE: &str = "memory_write";
/// `session_search`.
pub const SESSION_SEARCH: &str = "session_search";
/// `memory_search`.
pub const SEARCH: &str = "memory_search";
/// `memory_forget`.
pub const FORGET: &str = "memory_forget";

const READ: &[Effect] = &[Effect::ReadsPrivateData];
const CHANGE: &[Effect] = &[Effect::ModifiesData];

/// The four tools, core first: `memory_write`, `session_search`,
/// `memory_search`, `memory_forget`.
pub const MEMORY_SPECS: &[KitSpec] = &[
    KitSpec {
        kit: "memory",
        name: WRITE,
        description: "Save a lasting fact the person told you. No secrets or task progress.",
        fields: &[
            field("text", "string", "The fact, one sentence", true),
            field("quote", "string", "Their exact words", false),
            field("scope", "string", "user (default), app or agent", false),
            field("replaces", "string", "Id to revise, like m_7", false),
        ],
        effects: CHANGE,
        concurrency: Concurrency::Serial,
        scope: ScopeKind::Memory,
        core: true,
        since_revision: 9,
    },
    KitSpec {
        kit: "memory",
        name: SESSION_SEARCH,
        description: "Search this app's earlier conversations, or list recent ones. Give session to read one.",
        fields: &[
            field("query", "string", "Words to look for", false),
            field("session", "string", "A session id from a result, or this", false),
        ],
        effects: READ,
        concurrency: Concurrency::Parallel,
        scope: ScopeKind::Memory,
        core: true,
        since_revision: 9,
    },
    KitSpec {
        kit: "memory",
        name: SEARCH,
        description: "Find saved memories by words: up to five, each with its id and date.",
        fields: &[
            field("query", "string", "Words to look for", true),
            field("scope", "string", "user, app or agent; all if absent", false),
        ],
        effects: READ,
        concurrency: Concurrency::Parallel,
        scope: ScopeKind::Memory,
        core: false,
        since_revision: 9,
    },
    KitSpec {
        kit: "memory",
        name: FORGET,
        description: "Delete one saved memory for good. Use when the person asks to forget it.",
        fields: &[field("id", "string", "The memory's id, like m_7", true)],
        effects: CHANGE,
        concurrency: Concurrency::Serial,
        scope: ScopeKind::Memory,
        core: false,
        since_revision: 9,
    },
];

/// The spec of a memory tool, by name.
pub fn memory_spec(name: &str) -> Option<crate::payload::ToolSpec> {
    MEMORY_SPECS
        .iter()
        .find(|s| s.name == name)
        .map(KitSpec::tool_spec)
}

/// The scope id of saved memories about the person and for the app.
pub const SAVED: &str = "saved";
/// The scope id of the agent's own notes.
pub const NOTES: &str = "notes";
/// The scope id of the app's earlier conversations.
pub const SESSIONS: &str = "sessions";

/// Codes of the memory tools.
pub mod memory_errors {
    /// The quote is not the person's words in this conversation.
    pub const NO_EVIDENCE: &str = "memory.no_evidence";
    /// The text or quote looks like a secret.
    pub const NEVER_STORE: &str = "memory.never_store";
    /// The text, quote, query or scope is not valid.
    pub const INVALID: &str = "memory.invalid";
    /// The shelf is full.
    pub const FULL: &str = "memory.full";
    /// No such memory here.
    pub const NOT_FOUND: &str = "memory.not_found";
    /// Three saves failed this turn, or the store is busy.
    pub const TRY_LATER: &str = "memory.try_later";
    /// Memory is off or withheld here.
    pub const OFF: &str = "memory.off";
    /// Nothing matches.
    pub const NONE: &str = "memory.none";
    /// Every code of this module.
    pub const ALL: &[&str] = &[
        NO_EVIDENCE,
        NEVER_STORE,
        INVALID,
        FULL,
        NOT_FOUND,
        TRY_LATER,
        OFF,
        NONE,
    ];
}

/// Codes of `session_search`.
pub mod sessions_errors {
    /// Nothing matches.
    pub const NONE: &str = "sessions.none";
    /// Not one of the app's conversations.
    pub const UNKNOWN: &str = "sessions.unknown";
    /// The query is not valid.
    pub const QUERY: &str = "sessions.query";
    /// The search took too long.
    pub const SLOW: &str = "sessions.slow";
    /// Earlier conversations cannot be searched here.
    pub const UNAVAILABLE: &str = "sessions.unavailable";
    /// Every code of this module.
    pub const ALL: &[&str] = &[NONE, UNKNOWN, QUERY, SLOW, UNAVAILABLE];
}
