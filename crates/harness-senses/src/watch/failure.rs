// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A glance that failed (rule LIV-08): the five ways the person can act
//! on, and the line the turn's context holds instead of the screen.

use crate::screen::Permit;
use harness_core::kits::computer_errors::NO_APP;
use harness_core::senses::errors::{SENSES_NOT_PERMITTED, SENSES_TIMEOUT};

/// The code written to `screen_failed` when the host's deadline passed.
pub const TIMEOUT: &str = SENSES_TIMEOUT;

/// Why a glance failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlanceFailure {
    /// Accessibility is not allowed.
    NotPermitted,
    /// Allowed, and not yet in effect for the running helper.
    Restart,
    /// The helper is not there.
    NoHelper,
    /// It did not answer in time.
    TimedOut,
    /// No window is open.
    NoWindow,
}

impl GlanceFailure {
    /// From a sense code and the accessibility permission's state.
    pub fn from_code(code: &str, accessibility: Permit) -> Self {
        match code {
            SENSES_NOT_PERMITTED if accessibility == Permit::Restart => GlanceFailure::Restart,
            SENSES_NOT_PERMITTED => GlanceFailure::NotPermitted,
            SENSES_TIMEOUT => GlanceFailure::TimedOut,
            NO_APP => GlanceFailure::NoWindow,
            _ => GlanceFailure::NoHelper,
        }
    }

    /// `The screen could not be read: <reason>.`
    pub fn line(self) -> String {
        let reason = match self {
            GlanceFailure::NotPermitted => "the accessibility permission is missing",
            GlanceFailure::Restart => "the helper must be restarted for a new permission",
            GlanceFailure::NoHelper => "the helper is not running",
            GlanceFailure::TimedOut => "timed out",
            GlanceFailure::NoWindow => "no window is open",
        };
        format!("The screen could not be read: {reason}.")
    }
}
