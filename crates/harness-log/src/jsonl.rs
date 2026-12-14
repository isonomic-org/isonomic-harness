// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! JSONL generations: the interchange format for export, import and tests.
//!
//! A generation is one UTF-8 text: a header line naming the format and
//! schema version, then one event per line. Reading migrates older versions
//! one step at a time and refuses newer ones. A committed generation is
//! never rewritten; migration happens on read.
//!
//! A generation decodes whole or not at all. When a line fails, the error
//! names the line and, where one is at fault, the field. A line longer
//! than [`LINE_MAX`] is refused before it is parsed, and [`check_event`]
//! refuses to let one be written: the host checks every event with it
//! before it appends, so no log it writes holds a line [`decode`] refuses.

use crate::migrate::{self, StepError};
use harness_core::*;

/// The longest line [`decode`] parses, in bytes: 16 MiB. The largest real
/// events are a tool result at the loop's 64 KiB output limit and a
/// `step.start` listing every tool's spec, a few tens of KiB; the longest
/// line in the fixtures is under 4 KiB. The bound is far above all of
/// them and keeps one corrupt or hostile line from making the decoder
/// build an unbounded value tree.
pub const LINE_MAX: usize = 16 << 20;

/// A decoded generation.
#[derive(Clone, Debug, PartialEq)]
pub struct Generation {
    /// The version it was written at.
    pub written_version: u32,
    /// Its events, migrated to the current version.
    pub events: Vec<SessionEvent>,
}

/// Why a generation could not be read.
#[derive(Debug, PartialEq)]
pub enum LogError {
    /// No header line.
    Empty,
    /// The header is not a session-log header.
    Header(String),
    /// Written by a newer schema version.
    FutureVersion {
        /// The version found.
        found: u32,
        /// The newest this build reads.
        supported: u32,
    },
    /// No migration from this version.
    NoMigration(u32),
    /// A line did not parse.
    Line {
        /// Its 1-based line number.
        line: usize,
        /// Why.
        error: String,
    },
    /// A line is longer than [`LINE_MAX`]; it was not parsed.
    LineTooLong {
        /// Its 1-based line number.
        line: usize,
        /// Its length in bytes.
        bytes: usize,
        /// The longest line decoded.
        max: usize,
    },
    /// An event whose line would be longer than [`LINE_MAX`]; it is not
    /// written.
    EventTooLong {
        /// The event's seq.
        seq: Seq,
        /// Its type.
        kind: String,
        /// Its line's length in bytes.
        bytes: usize,
        /// The longest line written.
        max: usize,
    },
    /// A field of a line's event is missing or malformed, or (for an
    /// older version) lacks a value its migration would have to make up.
    Field {
        /// Its 1-based line number.
        line: usize,
        /// The field, as the line names it.
        field: String,
        /// Why.
        error: String,
    },
}

impl core::fmt::Display for LogError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            LogError::Empty => f.write_str("empty generation"),
            LogError::Header(e) => write!(f, "bad header: {e}"),
            LogError::FutureVersion { found, supported } => {
                write!(f, "version {found} is newer than {supported}")
            }
            LogError::NoMigration(v) => write!(f, "no migration from version {v}"),
            LogError::Line { line, error } => write!(f, "line {line}: {error}"),
            LogError::LineTooLong { line, bytes, max } => {
                write!(f, "line {line}: {bytes} bytes, more than {max}")
            }
            LogError::EventTooLong {
                seq,
                kind,
                bytes,
                max,
            } => write!(
                f,
                "event {seq} ({kind}) takes {bytes} bytes, more than the {max} a log line may"
            ),
            LogError::Field { line, field, error } => {
                write!(f, "line {line}: field `{field}`: {error}")
            }
        }
    }
}

impl std::error::Error for LogError {}

/// The length of `value` as JSON, in bytes.
pub fn json_len<T: serde::Serialize + ?Sized>(value: &T) -> usize {
    // A value that cannot be written counts as too long to write.
    serde_json::to_vec(value).map_or(usize::MAX, |v| v.len())
}

/// Refuse an event whose line would be longer than [`LINE_MAX`], which
/// [`decode`] would refuse to read back: written, it would make the whole
/// generation unreadable.
pub fn check_event(e: &SessionEvent) -> Result<(), LogError> {
    let bytes = json_len(e);
    if bytes <= LINE_MAX {
        return Ok(());
    }
    Err(LogError::EventTooLong {
        seq: e.seq,
        kind: e.event.type_name().to_owned(),
        bytes,
        max: LINE_MAX,
    })
}

/// Write events as a generation at the current version, under the header
/// [`LogHeader::for_events`] gives them: its revision is the lowest that
/// covers every event, so a log with no item of a later revision says 1.
/// It writes what it is given: an event [`check_event`] refuses makes a
/// generation [`decode`] refuses.
pub fn encode(events: &[SessionEvent]) -> String {
    let header = LogHeader::for_events(events);
    let mut out = serde_json::to_string(&header).expect("header serializes");
    out.push('\n');
    for e in events {
        out.push_str(&serde_json::to_string(e).expect("event serializes"));
        out.push('\n');
    }
    out
}

/// Read a generation, migrating it to the current version. Any revision
/// of a version this build reads is accepted.
pub fn decode(text: &str) -> Result<Generation, LogError> {
    let mut lines = text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty());
    let (_, first) = lines.next().ok_or(LogError::Empty)?;
    let header: serde_json::Value =
        serde_json::from_str(first).map_err(|e| LogError::Header(e.to_string()))?;
    if header["format"].as_str() != Some(LOG_FORMAT) {
        return Err(LogError::Header(format!("format {}", header["format"])));
    }
    let version = header["version"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| LogError::Header("no version".into()))?;
    if version > SCHEMA_VERSION {
        return Err(LogError::FutureVersion {
            found: version,
            supported: SCHEMA_VERSION,
        });
    }
    let mut events = Vec::new();
    for (n, line) in lines {
        events.push(decode_line(n + 1, line, version)?);
    }
    Ok(Generation {
        written_version: version,
        events,
    })
}

/// One event line, numbered from 1, written at `version`.
fn decode_line(n: usize, line: &str, version: u32) -> Result<SessionEvent, LogError> {
    if line.len() > LINE_MAX {
        return Err(LogError::LineTooLong {
            line: n,
            bytes: line.len(),
            max: LINE_MAX,
        });
    }
    let value = migrated(n, line, version)?;
    serde_json::from_value(value).map_err(|e| {
        // The failure path only: read the line again and name the field.
        let found = migrated(n, line, version)
            .ok()
            .and_then(|v| crate::probe::field_error(&v));
        match found {
            Some((field, error)) if !field.is_empty() => LogError::Field {
                line: n,
                field,
                error,
            },
            Some((_, error)) => LogError::Line { line: n, error },
            None => LogError::Line {
                line: n,
                error: e.to_string(),
            },
        }
    })
}

/// Line `n`, parsed and migrated from `version` to the current one.
fn migrated(n: usize, line: &str, version: u32) -> Result<serde_json::Value, LogError> {
    let mut value: serde_json::Value = serde_json::from_str(line).map_err(|e| LogError::Line {
        line: n,
        error: e.to_string(),
    })?;
    for from in version..SCHEMA_VERSION {
        value = migrate::step_checked(from, value).map_err(|e| match e {
            StepError::NoMigration(v) => LogError::NoMigration(v),
            StepError::Missing(field) => LogError::Field {
                line: n,
                field: field.into(),
                error: format!(
                    "missing or empty in a version {from} event, and no value is made up"
                ),
            },
        })?;
    }
    Ok(value)
}
