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
//!   Every store keeps each text to one line of at most [`TEXT_MAX`]
//!   bytes; the shelf limits are the harness's ([`ops`]).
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
//! - [`never_store`]: what memory never stores, by class.
//! - [`sql`]: the store over a SQL records database the engine
//!   hands in through [`sql::SqlDatabase`].
//!
//! The crate has no I/O: no files, processes or network.

pub mod block;
pub mod contract;
pub mod evidence;
mod fake;
pub mod find;
mod kit;

mod model;
pub mod never_store;
pub mod ops;
pub mod policy;
mod salted;
pub mod sensitive;
pub mod sql;

pub use fake::FakeMemoryStore;
pub use harness_core::hash::{sha256, sha256_hex};
pub use kit::MemoryKit;
pub use salted::{reference_hash, salted_hash};

use harness_core::future::BoxFuture;
use harness_core::{AppId, MemoryId, MemoryOp, MemoryRef, MemoryScope, Millis, SessionId};

/// The longest memory, in bytes.
pub const TEXT_MAX: usize = 400;
/// The longest memory, in characters: superseded by [`TEXT_MAX`], which
/// counts bytes. Every text within [`TEXT_MAX`] is within this.
#[deprecated(note = "use TEXT_MAX (bytes)")]
pub const MAX_CHARS: usize = TEXT_MAX;
/// The most memories of one scope: superseded by the shelf limits
/// [`ENTRIES_MAX`] and [`NOTES_MAX`], which the harness holds (`ops`).
#[deprecated(note = "use ENTRIES_MAX or NOTES_MAX")]
pub const MAX_PER_SCOPE: usize = ENTRIES_MAX;
/// The shortest quote of the person's words, in bytes after folding.
pub const QUOTE_MIN: usize = 8;
/// The longest quote, in bytes after folding.
pub const QUOTE_MAX: usize = 200;
/// The most entries of the user's shelf, and of one app's.
pub const ENTRIES_MAX: usize = 64;
/// The most bytes of text of the user's shelf, and of one app's.
pub const BYTES_MAX: usize = 8_192;
/// The most notes of one agent (an app's preset).
pub const NOTES_MAX: usize = 32;
/// The most bytes of text of one agent's notes.
pub const NOTES_BYTES_MAX: usize = 4_096;
/// How many revisions of a memory are kept: the latest ones. An older
/// revision is deleted with its salt.
pub const REVISIONS_KEPT: usize = 8;
/// Failed `memory_write` calls in a turn after which every further one
/// is `memory.try_later`.
pub const FAILURES_PER_TURN: u32 = 3;
/// The most results of one `memory_search`.
pub const SEARCH_LIMIT: usize = 5;
/// The longest query, in bytes.
pub const QUERY_MAX: usize = 200;
/// The words of a query that count.
pub const QUERY_WORDS: usize = 8;
/// The person's messages kept per session for the evidence rule.
pub const SAID_KEPT: usize = 64;
/// The bytes of each, from its start.
pub const SAID_BYTES: usize = 16 * 1024;

pub use model::*;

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
    /// passed over. Superseded by [`MemoryStore::touch`], which also
    /// records when; kept so a store written against it still builds.
    #[deprecated(note = "use MemoryStore::touch, which records when")]
    fn used<'a>(&'a self, ids: &'a [MemoryId]) -> BoxFuture<'a, ()>;

    /// Count one use of each of these memories, at `now`: `uses` goes up
    /// by one and `used` becomes `now`. Ids that are gone are passed over.
    /// The default counts the use only ([`MemoryStore::used`]).
    fn touch<'a>(&'a self, ids: &'a [MemoryId], now: Millis) -> BoxFuture<'a, ()> {
        let _ = now;
        #[allow(deprecated)]
        self.used(ids)
    }

    /// The current revision of `id` when it is within `place`; `None`
    /// otherwise, the same as for an id that never existed.
    fn find<'a>(&'a self, place: &'a Place, id: &'a MemoryId) -> BoxFuture<'a, Option<Memory>> {
        Box::pin(async move {
            let current = self.revisions(id).await.pop()?;
            place.holds(&current.place).then_some(current)
        })
    }

    /// Delete every memory within `place`, each with every revision and
    /// salt. Returns how many went.
    fn delete_all<'a>(&'a self, place: &'a Place) -> BoxFuture<'a, Result<u64, MemoryError>> {
        Box::pin(async move {
            let mut n = 0;
            for m in self.list(place).await {
                self.delete(&m.reference.id).await?;
                n += 1;
            }
            Ok(n)
        })
    }
}

/// The person's switches for one app, as the engine holds them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switches {
    /// The app holds the memory grant.
    pub granted: bool,
    /// The person paused memory everywhere.
    pub paused: bool,
    /// The person allowed memory to reach remote models.
    pub remote_allowed: bool,
}

impl Default for Switches {
    /// Granted (the engine's `memory_grant` says more), not paused, and
    /// no memory for remote models.
    fn default() -> Self {
        Self {
            granted: true,
            paused: false,
            remote_allowed: false,
        }
    }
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

    /// The person's switches for `app`, as they are now. The default:
    /// [`Switches::default`].
    fn switches(&self, app: &AppId) -> Switches {
        let _ = app;
        Switches::default()
    }

    /// The person paused or resumed memory everywhere, kept so that it
    /// outlasts a restart. The default keeps no switch and refuses
    /// ([`errors::BACKEND`]): an engine that offers the pause implements
    /// it, and nothing answers that memory paused when it did not.
    fn pause<'a>(&'a self, paused: bool) -> BoxFuture<'a, Result<(), MemoryError>> {
        let _ = paused;
        let msg = "This memory store keeps no pause; memory was not paused.";
        Box::pin(async move { Err(MemoryError::new(errors::BACKEND, msg)) })
    }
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
    if text.len() > TEXT_MAX || text.contains(['\n', '\r']) {
        let msg = format!(
            "A memory is one line of at most {TEXT_MAX} bytes; this one is {}.",
            text.len()
        );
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
