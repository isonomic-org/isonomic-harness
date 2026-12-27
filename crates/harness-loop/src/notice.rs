// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Engine notices (`Input::Notice`): events about the session that no
//! tool call wrote, such as a process that ended. One is written at once
//! when no step is open; otherwise it is held and written, in arrival
//! order, when that step ends (or, at the latest, directly before the next
//! `step.start`), so it never falls between a step's start and its end. A
//! notice never starts a turn. A session that fails writes what it holds
//! before its failed status. A loop that panicked is rebuilt from its
//! log, so what it held is gone with it; a notice says only that a
//! process ended, which the next read of that process says again.

use crate::machine::Phase;
use crate::Session;
use harness_core::Event;

impl Session {
    /// Whether a step is open: started and not yet ended.
    fn step_open(&self) -> bool {
        self.turn
            .as_ref()
            .is_some_and(|t| !matches!(t.phase, Phase::Between))
    }

    /// An engine notice: written now, or held for the next step's start.
    pub(crate) fn notice(&mut self, event: Event) {
        if self.step_open() {
            self.notices.push(event);
        } else {
            self.emit_apart(event);
        }
    }

    /// Write the held notices, in the order they came.
    pub(crate) fn write_notices(&mut self) {
        for event in std::mem::take(&mut self.notices) {
            self.emit_apart(event);
        }
    }
}
