// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The rate limit of one session: at most ten requests a minute to one
//! host, and ten searches. A sliding window over the times the session's
//! calls were admitted, on the time the host gives each call.

use harness_core::Millis;
use std::collections::{BTreeMap, VecDeque};

/// The window, in milliseconds.
pub const WINDOW_MS: u64 = 60_000;
/// The most requests one key gets in a window.
pub const PER_WINDOW: usize = 10;
/// The most keys one session keeps; the one used longest ago goes first.
pub const MAX_HOSTS: usize = 1000;

/// The request times of one session, per host.
#[derive(Clone, Debug, Default)]
pub struct Window {
    times: BTreeMap<String, VecDeque<Millis>>,
    /// Keys, the one used longest ago first.
    order: VecDeque<String>,
}

impl Window {
    /// Count a request to `key` at `now`, or give the whole seconds to
    /// wait. `key` is a host, or `"search"`.
    pub fn admit(&mut self, key: &str, now: Millis) -> Result<(), u64> {
        let times = self.times.entry(key.to_owned()).or_default();
        while times
            .front()
            .is_some_and(|t| t.saturating_add(WINDOW_MS) <= now)
        {
            times.pop_front();
        }
        if times.len() >= PER_WINDOW {
            let oldest = times.front().copied().unwrap_or(now);
            let wait = (oldest + WINDOW_MS).saturating_sub(now);
            return Err(wait.div_ceil(1000).max(1));
        }
        times.push_back(now);
        self.order.retain(|k| k != key);
        self.order.push_back(key.to_owned());
        while self.order.len() > MAX_HOSTS {
            if let Some(old) = self.order.pop_front() {
                self.times.remove(&old);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_key_goes_when_too_many_are_kept() {
        let mut w = Window::default();
        for i in 0..=MAX_HOSTS {
            w.admit(&format!("h{i}"), 0).unwrap();
        }
        assert_eq!(w.times.len(), MAX_HOSTS);
        assert!(!w.times.contains_key("h0"));
        for _ in 0..PER_WINDOW {
            w.admit("x", 5).unwrap();
        }
        assert_eq!(w.admit("x", 5), Err(60));
        assert_eq!(w.admit("x", 59_001), Err(2));
        assert_eq!(w.admit("x", 59_005), Err(1));
        assert_eq!(w.admit("x", 60_005), Ok(()));
    }
}
