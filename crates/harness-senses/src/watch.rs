// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Screen awareness (`docs/kits-senses.md`): the window in use as brief
//! text for a turn's context, and the watch that keeps a short ring of
//! glances while the person allows it. Everything here is pure; the
//! [`crate::screen::Desktop`] reads the screen.
//!
//! - [`redact`]: secret shapes hidden before anything else sees the text;
//! - [`glance`]: a glance, its cleaning and its hash;
//! - [`part`]: the part of the context, its cap and its cut;
//! - [`failure`]: the line of a glance that failed;
//! - [`exclusions`]: the windows that are never read;
//! - [`decide`]: whether a turn gets a glance;
//! - [`pacer`] and [`recall`]: when a watch glance is due, and the ring;
//! - [`indicators`]: what the person is shown;
//! - [`contract`]: the suite every backend's watch passes.

pub mod contract;
pub mod decide;
pub mod exclusions;
pub mod failure;
pub mod glance;
pub mod indicators;
pub mod pacer;
pub mod part;
pub mod recall;
pub mod redact;

pub use decide::{decide, Ask, Decision};
pub use exclusions::{add_exclusion, is_excluded, parse_exclusion, Exclusion, MAX_EXCLUSIONS};
pub use failure::{GlanceFailure, TIMEOUT};
pub use glance::{clean_header, glance_hash, prepare, Glance, GlanceAsk, GlanceSource};
pub use indicators::{
    point_label, share_text, EyeMark, Indicators, Overlay, ShareState, WatchEnd, WatchSink,
    WatchState,
};
pub use pacer::{Pacer, WatchEvent};
pub use part::{note_for, screen_cap, screen_part, Part};
pub use recall::{ago_suffix, no_watch, Recall, RecallGate};
pub use redact::{redact, HIDDEN};
