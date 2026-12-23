// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which schema revision an event needs.

use crate::event::{Event, SessionEvent};
use crate::payload::{Attempt, Compacted, TurnEnd};
use crate::{ErrorInfo, SCHEMA_REVISION};

/// The lowest schema revision whose readers understand a value in full.
///
/// Every change that adds a schema item adds or extends an impl here, in
/// the same change as the item. A type with no revision-2 item is 1.
pub trait Revised {
    /// 1 for a value that revision-1 readers understand in full, else the
    /// revision that introduced the newest item the value holds.
    fn revision(&self) -> u32;
}

impl Revised for SessionEvent {
    fn revision(&self) -> u32 {
        self.event.revision()
    }
}

impl Revised for Event {
    fn revision(&self) -> u32 {
        match self {
            Event::Compacted(p) => p.revision(),
            Event::Attempt(p) => p.revision(),
            Event::TurnEnd(p) => p.revision(),
            // A type this build does not know was written by a newer
            // revision; the file must say at least this build's.
            Event::Unknown(_) => SCHEMA_REVISION,
            _ => 1,
        }
    }
}

impl Revised for Compacted {
    fn revision(&self) -> u32 {
        match &self.summary {
            Some(s) if !s.carry.is_empty() => 2,
            _ => 1,
        }
    }
}

impl Revised for Attempt {
    fn revision(&self) -> u32 {
        self.error.as_ref().map_or(1, Revised::revision)
    }
}

impl Revised for TurnEnd {
    fn revision(&self) -> u32 {
        self.error.as_ref().map_or(1, Revised::revision)
    }
}

impl Revised for ErrorInfo {
    fn revision(&self) -> u32 {
        if self.retry_after_ms.is_some() {
            2
        } else {
            1
        }
    }
}
