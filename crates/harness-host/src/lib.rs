// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isonomic Harness host: the logic the engine links to run every session
//! for every app.
//!
//! - **Registry and isolation.** Sessions, owner app (from the capability
//!   token), principal, class, archive, rename, fork. An app reaches only
//!   its own sessions, presets and artifacts; another app's ids answer
//!   `NotFound`. The shell sees everything.
//! - **Dispatch and enforcement.** Engine and client tools, with policy
//!   applied to every kind equally, approvals that need a user-action
//!   token, budgets per session and per app, and an audit record of every
//!   tool call and approval.
//! - **Events.** Persist, then publish; subscribers resume from a sequence
//!   number with no gaps or duplicates; a slow subscriber never blocks the
//!   loop; live deltas ride a separate lossy channel.
//! - **Crash isolation and recovery.** A panic or a hang in one session
//!   seals its turn and marks it failed; nothing else notices. On start,
//!   interrupted turns are sealed.
//! - **Purge.** The shell deletes all of an app's sessions in one call.
//!
//! Everything outside goes through traits the engine implements
//! ([`traits`]); [`MemoryHost`] implements them all in memory. The host
//! names no async runtime: futures come from the traits.

mod actions;
mod admin;
mod agent_types;
mod allows;
mod api;
mod attach;
mod attention;
mod audit;
mod browser_control;
mod builder;
mod calls;
#[cfg(test)]
mod calls_tests;
mod cancel;
mod captures;
mod changes;
mod compact;
mod connector_gate;
mod create_at;
mod deadline;
mod decide;
mod delegate;
#[cfg(test)]
mod delegate_tests;
mod deny;
mod deps;
mod device_kits;
mod early;
mod events;
pub mod exec;
mod export;
mod feedback;
mod files_undo;
mod flush;
mod fork;
mod host;
#[cfg(test)]
mod inner_tests;
mod interrupted;
mod kits;
mod kitset;
mod listing;
mod memories;
mod memory;
mod memory_api;
mod memory_tools;
mod mode;
pub mod model_contract;
mod notes;
mod notices;
mod offer;
mod past;
mod presets;
mod process_feed;
mod processes;
mod progress;
mod purge;
mod read_aloud;
mod recall;
pub mod rerun;
mod results;
mod rewind;
mod running;
mod screen;
mod screen_list;
mod sessions;
mod skills;
mod speech;
mod start;
mod stream;
#[cfg(test)]
mod stream_tests;
#[cfg(test)]
mod taken_tests;
mod titles;
pub mod traits;
mod types;
mod types_memory;
pub mod user_actions;
mod wake;
mod watch;
mod web;
#[cfg(test)]
mod web_tests;

pub use agent_types::*;
pub use attention::{attention_of, AttentionFeed};
pub use audit::AUDIT_KINDS;
pub use browser_control::BrowserPage;
pub use builder::MemoryHostBuilder;
pub use captures::{DictationEntry, DictationFilter, StopInput};
pub use changes::{changes_of, ChangeState, ChangedFile};
pub use events::{Subscription, Update};
pub use exec::{InProcessExecutor, ManualClock, MemorySpawner};
pub use files_undo::UndoReport;
pub use harness_loop::{CaptureDelta, CaptureInfo, CapturePhase, CaptureSpec};
pub use host::{Deps, Host};
pub use interrupted::repeated;
pub use memory::scripted;
pub use memory::{
    memory_config, mix, FixedLocale, Lane, Lcg, MemoryBlobs, MemoryClients, MemoryHost, MixEntry,
    ModelFault, Reply, ScriptedModel, Seen,
};
pub use memory_api::{MemoryPut, MemoryQuery};
pub use memory_tools::memory_spec;
pub use presets::{MemoryPresets, PresetRecord, PresetStore};
pub use processes::{ProcessRow, TYPED_MAX};
pub use read_aloud::ReadAloud;
pub use recall::resolve_refs;
pub use speech::{FolderAudio, ReadPhase, SpeechUpdate};
pub use traits::*;
pub use types::*;
pub use types_memory::*;
pub use user_actions::MemoryScopes;
pub use web::WebDeps;
