// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isonomic Harness log.
//!
//! The append-only session log is the only record of what the model saw.
//! This crate holds:
//!
//! - [`SessionStore`], the storage trait the engine implements (an
//!   append-only table in its database), and [`MemoryStore`].
//! - The JSONL interchange format: versioned generations, one-step
//!   migrations, refusal of future versions ([`jsonl`], [`migrate`]).
//! - [`ModelRequest`] and [`request_for`], which rebuild every model request
//!   from the log alone, byte for byte, and [`recall`], which resolves
//!   the memory references in a request.
//! - [`check_request`], which says whether a request is well formed, for
//!   tests to run on every request a model receives.
//! - [`context_snapshot`], a request as readable lines for snapshots.
//! - [`pictures`], how picture attachments reach a model that reads
//!   images.
//! - [`tokens`], the token estimate of a request, by character class.
//! - [`view::HistoryView`], the model history kept in step with the log,
//!   whose requests equal [`request_for`]'s.
//! - [`faults::FaultyStore`], a store that follows a fault plan, for tests.

pub mod capture;
pub mod check;
pub mod export;
pub mod faults;
pub mod history;
pub mod jsonl;
pub mod memory;
pub mod migrate;
pub mod model;
pub mod notes;
pub mod pages;
pub mod pictures;
mod probe;
pub mod recall;
pub mod render;
pub mod search;
pub mod store;
pub mod tokens;
pub mod view;

pub use check::check_request;
pub use history::{heuristic_title, request_for, resolve_fork, HistoryError};
pub use jsonl::{check_event, decode, encode, json_len, Generation, LogError, LINE_MAX};
pub use model::{Message, ModelEvent, ModelRequest, ModelStop, Part, RequestHints, Role};
pub use render::context_snapshot;
pub use store::{all_meta, MemoryStore, SessionMeta, SessionStore, StoreError, META_PAGE};
pub use view::{HistoryView, ViewOptions};
