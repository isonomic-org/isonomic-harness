// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! When a watch glance is due (rules LIV-12 and LIV-30.2). Pure: the
//! desktop reports focus and text changes and owns the timer; there is
//! no polling, so with no event there is no glance.

use harness_core::Millis;
use std::collections::BTreeMap;

/// A glance after a change of the window in front waits this long.
pub const FOCUS_SETTLE_MS: u64 = 300;
/// A glance after a change of text waits for this much quiet.
pub const TEXT_QUIET_MS: u64 = 1_000;
/// The shortest time between two glances of one window after a text change.
pub const SAME_WINDOW_MS: u64 = 10_000;
/// The shortest time between any two glances.
pub const ANY_GLANCE_MS: u64 = 1_000;
/// A glance slower than this counts toward the back-off.
pub const SLOW_GLANCE_MS: u32 = 150;
/// After this many slow glances of one window in a row, it backs off.
pub const SLOW_RUN: u8 = 3;
/// The shortest time between glances of a window that backed off.
pub const SLOW_WINDOW_MS: u64 = 30_000;

/// What the helper reports while a watch runs. `window` is an opaque key;
/// it carries no text.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchEvent {
    /// The window in front changed.
    Focus {
        /// The window now in front.
        window: String,
        /// When.
        at: Millis,
    },
    /// The text or the selection of the window in front changed.
    Text {
        /// The window.
        window: String,
        /// When.
        at: Millis,
    },
}

#[derive(Clone, Debug, Default)]
struct Seen {
    last_at: Millis,
    hash: String,
    slow: u8,
}

/// Decides when a watch glance is due.
#[derive(Clone, Debug, Default)]
pub struct Pacer {
    pending: Option<(String, Millis)>,
    last_any: Option<Millis>,
    windows: BTreeMap<String, Seen>,
}

impl Pacer {
    /// Nothing pending, nothing seen.
    pub fn new() -> Self {
        Self::default()
    }

    /// The shortest time between glances of `window` after a text change.
    pub fn interval_ms(&self, window: &str) -> u64 {
        match self.windows.get(window) {
            Some(w) if w.slow >= SLOW_RUN => SLOW_WINDOW_MS,
            _ => SAME_WINDOW_MS,
        }
    }

    /// Note an event.
    pub fn event(&mut self, event: &WatchEvent) {
        match event {
            WatchEvent::Focus { window, at } => {
                self.pending = Some((window.clone(), at + FOCUS_SETTLE_MS));
            }
            WatchEvent::Text { window, at } => {
                let after = self
                    .windows
                    .get(window)
                    .map(|w| w.last_at + self.interval_ms(window));
                let due = (at + TEXT_QUIET_MS).max(after.unwrap_or(0));
                self.pending = Some((window.clone(), due));
            }
        }
    }

    /// The earliest time a glance is due, if one is pending.
    pub fn due_at(&self) -> Option<Millis> {
        let (_, due) = self.pending.as_ref()?;
        let floor = self.last_any.map_or(0, |t| t + ANY_GLANCE_MS);
        Some((*due).max(floor))
    }

    /// The window to glance at when one is due at `now`. Clears it.
    pub fn take(&mut self, now: Millis) -> Option<String> {
        if self.due_at().is_some_and(|due| now >= due) {
            return self.pending.take().map(|(w, _)| w);
        }
        None
    }

    /// Record a glance that was taken. False when `hash` equals the last
    /// glance of that window: the caller drops it.
    pub fn took(&mut self, window: &str, at: Millis, took_ms: u32, hash: &str) -> bool {
        self.last_any = Some(at);
        let w = self.windows.entry(window.to_owned()).or_default();
        w.last_at = at;
        w.slow = match took_ms > SLOW_GLANCE_MS {
            true => w.slow.saturating_add(1),
            false => 0,
        };
        let new = w.hash != hash;
        w.hash = hash.to_owned();
        new
    }

    /// Forget pending work and what was seen (a pause, an end).
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}
