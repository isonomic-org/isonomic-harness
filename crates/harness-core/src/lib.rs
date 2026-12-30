// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isonomic Harness core types.
//!
//! The session event schema, ids, content blocks, session classes, errors and
//! the clock. Pure types with serde as the only dependency, so the SDK can
//! re-export them to every app.
//!
//! The schema reference is `docs/schema.md`; the JSON Schema is
//! [`JSON_SCHEMA`], also at `crates/harness-core/schema/session-event.v1.json`,
//! with its payload definitions in the files of [`SCHEMA_PARTS`].

pub mod access;
mod approval;
pub mod ask;
pub mod attach;
pub mod block;
#[macro_use]
mod kinds;
pub mod capture;
pub mod class;
pub mod clock;
mod codes;
pub mod components;
pub mod contract;
pub mod control;
pub mod display;
pub mod error;
pub mod event;
pub mod fault;
pub mod feedback;
pub mod frame;
pub mod future;
pub mod hash;
pub mod ids;
pub mod injection;
pub mod input_view;
pub mod kits;
pub mod lists;
pub mod live;
pub mod memory;
pub mod notes;
pub mod offer;
mod payload;
pub mod policy_codes;
pub mod privacy;
pub mod process;
mod revision;
pub mod rewind;
pub mod runtime;
pub mod safe;
pub mod screen;
pub mod search;
pub mod secrets;
pub mod senses;
pub mod shell;
pub mod skills;
pub mod speech_text;
pub mod text;
pub mod value;

pub use block::{Attachment, Block, MemoryRef};
pub use class::SessionClass;
pub use clock::Clock;
pub use codes::all_codes;
pub use control::BrowserControl;
pub use error::{Error, ErrorInfo};
pub use event::*;
pub use feedback::{Feedback, FeedbackNow, Rating};
pub use ids::*;
pub use live::{DeltaKind, LiveDelta, LiveOutput};
pub use memory::MemoryEvent;
pub use revision::Revised;
pub use rewind::{RewindWhat, Rewound};
pub use value::{Number, Value};

use serde::{Deserialize, Serialize};

/// The schema version. It changes only with a migration (one version per
/// migration); readers refuse a newer version.
pub const SCHEMA_VERSION: u32 = 1;

/// The schema revision within [`SCHEMA_VERSION`] this build writes and
/// reads. Revisions are additive: new event types, new optional fields and
/// new enum values. Readers accept every revision of their version and
/// render what they don't know generically. Revisions 2 to 15 add the
/// items `docs/schema-revisions.md` lists under their names. A log
/// file's header names the lowest revision that covers its events
/// ([`LogHeader::for_events`]), so a file with no later item still
/// says 1.
pub const SCHEMA_REVISION: u32 = 15;

/// The `format` value of a JSONL session-log header line.
pub const LOG_FORMAT: &str = "isonomic.session-log";

/// The root of the JSON Schema (draft 2020-12) for one session event,
/// schema v1: the envelope and the shared scalars. Payload definitions live
/// in the files of [`SCHEMA_PARTS`] and are reached by `$ref` values of the
/// form `"<file>#/$defs/<name>"`; a bundler copies every part's `$defs`
/// into the root's and rewrites those references to `"#/$defs/<name>"`.
pub const JSON_SCHEMA: &str = include_str!("../schema/session-event.v1.json");

/// The file name of [`JSON_SCHEMA`], as the parts name it in `$ref`.
pub const SCHEMA_ROOT: &str = "session-event.v1.json";

/// The other files of the JSON Schema, as (file name, text), in the order
/// a bundler merges them. A definition name is unique across the root and
/// every part.
pub const SCHEMA_PARTS: &[(&str, &str)] = &[
    (
        "events-session.v1.json",
        include_str!("../schema/events-session.v1.json"),
    ),
    (
        "events-turn.v1.json",
        include_str!("../schema/events-turn.v1.json"),
    ),
    (
        "events-tool.v1.json",
        include_str!("../schema/events-tool.v1.json"),
    ),
    ("blocks.v1.json", include_str!("../schema/blocks.v1.json")),
    ("capture.v1.json", include_str!("../schema/capture.v1.json")),
    (
        "capture-dictation.v1.json",
        include_str!("../schema/capture-dictation.v1.json"),
    ),
    ("process.v1.json", include_str!("../schema/process.v1.json")),
    ("browser.v1.json", include_str!("../schema/browser.v1.json")),
    ("agents.v1.json", include_str!("../schema/agents.v1.json")),
    (
        "feedback.v1.json",
        include_str!("../schema/feedback.v1.json"),
    ),
];

/// The first line of every JSONL session-log generation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogHeader {
    /// Always [`LOG_FORMAT`].
    pub format: String,
    /// The schema version of every event in the generation.
    pub version: u32,
    /// The lowest schema revision that covers every event of the file
    /// (not the writer's own revision): 1 when no event holds an item of a
    /// later revision. Readers accept any revision of their version.
    pub revision: u32,
}

impl LogHeader {
    /// This build's version and revision. Writers of files use
    /// [`for_events`](Self::for_events).
    pub fn current() -> Self {
        Self {
            format: LOG_FORMAT.to_owned(),
            version: SCHEMA_VERSION,
            revision: SCHEMA_REVISION,
        }
    }

    /// The header for a file that holds exactly `events`: this build's
    /// version and the lowest revision that covers every event. An empty
    /// slice gives revision 1.
    pub fn for_events(events: &[SessionEvent]) -> Self {
        let revision = events.iter().map(Revised::revision).max().unwrap_or(1);
        Self {
            format: LOG_FORMAT.to_owned(),
            version: SCHEMA_VERSION,
            revision,
        }
    }

    /// Accept this header for reading, or say why not.
    pub fn check(&self) -> Result<(), Error> {
        if self.format != LOG_FORMAT {
            return Err(Error::Format(self.format.clone()));
        }
        if self.version > SCHEMA_VERSION {
            return Err(Error::FutureVersion {
                found: self.version,
                supported: SCHEMA_VERSION,
            });
        }
        Ok(())
    }
}
