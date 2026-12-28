// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Plan mode: what a session lets the model do. The mode in force is the
//! last `session.status` of the log that names one; a change applies from
//! the next step.

use harness_core::{Event, Mode, SessionEvent};

/// The mode in force: the last `session.status.mode` of the log, else
/// `Normal`.
pub fn mode_of(events: &[SessionEvent]) -> Mode {
    let modes = events.iter().rev().find_map(|e| match &e.event {
        Event::SessionStatus(s) => s.mode.clone(),
        _ => None,
    });
    modes.unwrap_or(Mode::Normal)
}
