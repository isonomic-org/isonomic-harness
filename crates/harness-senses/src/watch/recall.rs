// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The ring of a running watch's glances (rule LIV-13). Memory only: it
//! is dropped when the watch ends or pauses, and never written out.

use super::exclusions::{is_excluded, Exclusion};
use super::glance::Glance;
use crate::SenseError;
use harness_core::future::BoxFuture;
use harness_core::kits::computer_errors::{BAD_INPUT, NO_GLANCE, NO_WATCH};
use harness_core::{Millis, SessionId};
use std::collections::VecDeque;

/// The most glances kept.
pub const RECALL_GLANCES: usize = 20;
/// The oldest a kept glance may be.
pub const RECALL_AGE_MS: u64 = 600_000;
/// The most text the ring keeps, in bytes.
pub const RECALL_BYTES: usize = 262_144;
/// The furthest back a recall reaches, in minutes.
pub const RECALL_MAX_MINUTES: u8 = 10;
/// How far from the asked time a glance may be.
pub const RECALL_NEAR_MS: u64 = 120_000;

/// The answer of a recall with no watch to read from.
pub fn no_watch() -> SenseError {
    let why = "No screen watch is running, so the past screen is not known.";
    SenseError::new(NO_WATCH, why)
}

/// Whoever starts the screen watches says whether a session's ring may
/// be read: a host answers yes only for a watch of its own that still
/// stands, so a watch the desktop runs without it is never read.
pub trait RecallGate: Send + Sync {
    /// Whether `session`'s ring may be read now.
    fn allows<'a>(&'a self, session: &'a SessionId) -> BoxFuture<'a, bool>;
}

/// The ring of a running watch's glances, oldest first.
#[derive(Clone, Debug, Default)]
pub struct Recall {
    ring: VecDeque<Glance>,
}

impl Recall {
    /// An empty ring.
    pub fn new() -> Self {
        Self::default()
    }

    fn drop_old(&mut self, now: Millis) {
        while self
            .ring
            .front()
            .is_some_and(|g| now.saturating_sub(g.at) > RECALL_AGE_MS)
        {
            self.ring.pop_front();
        }
    }

    /// Add a prepared glance, then drop by age, count and bytes, oldest first.
    pub fn push(&mut self, glance: Glance, now: Millis) {
        self.ring.push_back(glance);
        self.drop_old(now);
        while self.ring.len() > RECALL_GLANCES || self.bytes() > RECALL_BYTES {
            self.ring.pop_front();
        }
    }

    /// The glance nearest to `minutes` before `now`, of `app` when given
    /// (name or identifier, without case).
    pub fn nearest(
        &mut self,
        now: Millis,
        minutes: u8,
        app: Option<&str>,
    ) -> Result<&Glance, SenseError> {
        if !(1..=RECALL_MAX_MINUTES).contains(&minutes) {
            return Err(SenseError::new(
                BAD_INPUT,
                "ago must be from 1 to 10 (minutes).",
            ));
        }
        self.drop_old(now);
        let target = now.saturating_sub(u64::from(minutes) * 60_000);
        let of_app = |g: &&Glance| {
            app.is_none_or(|a| {
                g.app.eq_ignore_ascii_case(a.trim()) || g.bundle.eq_ignore_ascii_case(a.trim())
            })
        };
        // Newest first, so a tie keeps the newer.
        let best = (self.ring.iter().rev().filter(of_app)).min_by_key(|g| g.at.abs_diff(target));
        match best.filter(|g| g.at.abs_diff(target) <= RECALL_NEAR_MS) {
            Some(g) => Ok(g),
            None => Err(SenseError::new(
                NO_GLANCE,
                format!("Nothing was kept from about {minutes} minutes ago."),
            )),
        }
    }

    /// The newest glance when it is of the app `window` (an identifier)
    /// and at most `max_age_ms` old.
    pub fn fresh(&mut self, now: Millis, window: &str, max_age_ms: u64) -> Option<&Glance> {
        let g = self.ring.back()?;
        (g.bundle == window && now.saturating_sub(g.at) <= max_age_ms).then_some(g)
    }

    /// Drop every glance an exclusion list now covers. Returns how many.
    pub fn drop_excluded(&mut self, person: &[Exclusion]) -> usize {
        let before = self.ring.len();
        self.ring
            .retain(|g| !is_excluded(&g.bundle, &g.window, g.excluded, person));
        before - self.ring.len()
    }

    /// Drop everything.
    pub fn clear(&mut self) {
        self.ring.clear();
    }

    /// How many glances are kept.
    pub fn len(&self) -> usize {
        self.ring.len()
    }

    /// Whether none is kept.
    pub fn is_empty(&self) -> bool {
        self.ring.is_empty()
    }

    /// The bytes of the kept glances' text.
    pub fn bytes(&self) -> usize {
        self.ring.iter().map(|g| g.text.len()).sum()
    }
}

/// The header suffix of a recalled read: `(as it was M minutes ago; refs
/// cannot be used)`, M the age rounded to a minute, at least 1.
pub fn ago_suffix(now: Millis, at: Millis) -> String {
    let m = (now.saturating_sub(at) + 30_000) / 60_000;
    format!("(as it was {} minutes ago; refs cannot be used)", m.max(1))
}
