// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether a turn gets a glance (rule LIV-01): the person's flag or a
//! running watch wants one, and every condition must hold, checked in a
//! fixed order so the first that fails names the reason.

use harness_core::screen::ScreenMode;
use harness_core::SessionClass;

/// The facts that decide whether a turn gets a glance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask<'a> {
    /// The preset's `[context] screen`.
    pub mode: ScreenMode,
    /// The session's class.
    pub class: &'a SessionClass,
    /// The caller is the shell, or the session's own app and first party.
    pub owner: bool,
    /// The read grant on `screen:apps` answers allow.
    pub granted: bool,
    /// A desktop is present.
    pub desktop: bool,
    /// The input's `screen` flag.
    pub flagged: bool,
    /// A screen watch of this session runs and is not paused.
    pub watching: bool,
}

/// What a turn does about the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Take a glance; `flash` is true for a flagged input.
    Glance {
        /// Show "Reading the screen".
        flash: bool,
    },
    /// Nothing wanted, nothing recorded.
    None,
    /// The person asked and a condition failed: one of
    /// [`harness_core::screen::SKIP_REASONS`].
    Skipped(&'static str),
}

/// Decide for one turn.
pub fn decide(ask: &Ask<'_>) -> Decision {
    let wanted = ask.flagged || (ask.mode == ScreenMode::Watch && ask.watching);
    if !wanted {
        return Decision::None;
    }
    let failed = [
        (ask.mode == ScreenMode::Off, "preset"),
        (*ask.class != SessionClass::Interactive, "class"),
        (!ask.owner, "caller"),
        (!ask.granted, "grant"),
        (!ask.desktop, "unavailable"),
    ];
    match failed.iter().find(|(fails, _)| *fails) {
        Some((_, why)) if ask.flagged => Decision::Skipped(why),
        Some(_) => Decision::None,
        None => Decision::Glance { flash: ask.flagged },
    }
}
