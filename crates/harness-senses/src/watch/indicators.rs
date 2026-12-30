// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the person is shown (rules LIV-16, LIV-17, LIV-19): the eye mark
//! of a watch, the flash of a read, whether the overlays show in a share,
//! a pointing mark's label, and how a watch ends by itself.

use crate::SenseError;
use harness_core::kits::computer_errors::TOO_LONG;
use harness_core::{Millis, SessionId};

/// The eye mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EyeMark {
    /// No watch runs.
    #[default]
    None,
    /// A watch runs.
    Watching,
    /// Every running watch is paused.
    Paused,
}

/// Whether the product's overlays show when the person shares the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShareState {
    /// Left out of shares, recordings and screenshots.
    Hidden,
    /// Shown in them.
    Visible,
    /// The system's capture path may not honour the mark.
    #[default]
    Unknown,
}

/// What the helper shows the person now.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Indicators {
    /// The eye mark.
    pub eye: EyeMark,
    /// The overlays in a share.
    pub share: ShareState,
    /// "Reading the screen" is shown until this time.
    pub flash_until: Option<Millis>,
}

impl Indicators {
    /// The indicators from their three parts.
    pub fn new(eye: EyeMark, share: ShareState, flash_until: Option<Millis>) -> Self {
        Indicators {
            eye,
            share,
            flash_until,
        }
    }
}

/// The words for a share state. `Unknown` never claims invisibility.
pub fn share_text(state: ShareState) -> &'static str {
    match state {
        ShareState::Hidden => "Hidden from sharing",
        ShareState::Visible => "Visible when sharing",
        ShareState::Unknown => "May be visible to others on this system",
    }
}

/// Whether a session's watch runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WatchState {
    /// No watch.
    #[default]
    Off,
    /// It runs.
    Running,
    /// It is paused.
    Paused,
}

/// What a watch counted when it ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WatchEnd {
    /// Glances taken.
    pub glances: u32,
    /// The pauses, added up.
    pub paused_ms: u64,
}

/// Where the desktop reports that a watch ended by itself.
pub trait WatchSink: Send + Sync {
    /// `reason` is `revoked` or `failed`; `code` is a sense code or empty.
    fn ended(&self, session: &SessionId, reason: &str, code: &str, end: WatchEnd);
}

/// Whether the product's own overlays were left out of a capture of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Overlay {
    /// No capture of the screen was taken.
    #[default]
    NotTaken,
    /// They were left out.
    Excluded,
    /// They may be in it, and why.
    NotExcluded(String),
}

/// The longest label of a pointing mark, in characters.
const LABEL_CHARS: usize = 80;

/// A pointing mark's label: a line break is refused, other control
/// characters are removed, over 80 characters is refused.
pub fn point_label(raw: &str) -> Result<String, SenseError> {
    if raw.contains(['\n', '\r']) {
        return Err(SenseError::new(TOO_LONG, "A label is one line."));
    }
    let label: String = raw.chars().filter(|c| !c.is_control()).collect();
    if label.chars().count() > LABEL_CHARS {
        return Err(SenseError::new(
            TOO_LONG,
            "A label is at most 80 characters.",
        ));
    }
    Ok(label)
}
