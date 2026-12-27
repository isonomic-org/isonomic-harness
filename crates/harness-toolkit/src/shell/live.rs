// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Live output for the person's view, bounded per call: one message every
//! [`LIVE_EVERY_MS`] at most, each at most [`LIVE_MAX`] bytes, the oldest
//! text dropped first when the view falls behind. Nothing here is stored
//! or sent to the model.

use super::clean::Cleaner;
use harness_core::shell::{LIVE_EVERY_MS, LIVE_MAX};
use harness_core::Millis;

/// Bounds live output of one call.
#[derive(Clone, Debug, Default)]
pub struct Limiter {
    cleaner: Cleaner,
    pending: String,
    last: Option<Millis>,
    skipped: bool,
}

impl Limiter {
    /// A limiter that has sent nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Take raw output at `now`: the message to send now, if one is due,
    /// and whether older text was dropped before it.
    pub fn push(&mut self, now: Millis, raw: &str) -> Option<(String, bool)> {
        let clean = self.cleaner.push(raw);
        self.pending.push_str(&clean);
        if self.pending.len() > LIVE_MAX {
            let mut from = self.pending.len() - LIVE_MAX;
            while !self.pending.is_char_boundary(from) {
                from += 1;
            }
            self.pending.drain(..from);
            self.skipped = true;
        }
        self.flush(now)
    }

    /// Whether the interval since the last message has passed at `now`.
    pub fn due(&self, now: Millis) -> bool {
        self.last
            .is_none_or(|l| now.saturating_sub(l) >= LIVE_EVERY_MS)
    }

    /// What is pending, once the interval has passed.
    pub fn flush(&mut self, now: Millis) -> Option<(String, bool)> {
        if self.pending.is_empty() || !self.due(now) {
            return None;
        }
        self.last = Some(now);
        Some(self.take())
    }

    /// Everything pending, when the call's result is written.
    pub fn drain(&mut self) -> Option<(String, bool)> {
        self.pending.push_str(&self.cleaner.finish());
        (!self.pending.is_empty()).then(|| self.take())
    }

    fn take(&mut self) -> (String, bool) {
        let text = std::mem::take(&mut self.pending);
        (text, std::mem::take(&mut self.skipped))
    }
}
