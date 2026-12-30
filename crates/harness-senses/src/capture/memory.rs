// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! An indicator that remembers what it was told, for tests.

use super::{Indicator, IndicatorKey};
use crate::{SenseError, SenseResult};
use harness_core::future::BoxFuture;
use harness_core::senses::errors;
use harness_core::{CaptureId, SessionId};
use std::sync::Mutex;

/// What a [`MemoryIndicator`] was told: a key that was set, or `None` for
/// a clear.
pub type Shown = (SessionId, CaptureId, Option<IndicatorKey>);

/// An indicator in memory. It can be told to fail its `n`th set.
#[derive(Default)]
pub struct MemoryIndicator {
    calls: Mutex<Vec<Shown>>,
    sets: Mutex<u32>,
    fail_on: Mutex<Option<u32>>,
}

impl MemoryIndicator {
    /// One that works.
    pub fn new() -> Self {
        Self::default()
    }

    /// Fail the `n`th set from the first, 1 for the first.
    pub fn fail_on(&self, n: u32) {
        *self.fail_on.lock().unwrap_or_else(|e| e.into_inner()) = Some(n);
    }

    /// Every set and clear, in order.
    pub fn calls(&self) -> Vec<Shown> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Indicator for MemoryIndicator {
    fn set<'a>(
        &'a self,
        session: &'a SessionId,
        capture: &'a CaptureId,
        key: IndicatorKey,
    ) -> BoxFuture<'a, SenseResult<()>> {
        let n = {
            let mut sets = self.sets.lock().unwrap_or_else(|e| e.into_inner());
            *sets += 1;
            *sets
        };
        let fails = *self.fail_on.lock().unwrap_or_else(|e| e.into_inner()) == Some(n);
        if !fails {
            let shown = (session.clone(), capture.clone(), Some(key));
            self.calls
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(shown);
        }
        Box::pin(async move {
            match fails {
                true => Err(SenseError::new(
                    errors::SENSES_UNAVAILABLE,
                    "The recording mark cannot be shown.",
                )),
                false => Ok(()),
            }
        })
    }

    fn clear<'a>(&'a self, session: &'a SessionId, capture: &'a CaptureId) -> BoxFuture<'a, ()> {
        let shown = (session.clone(), capture.clone(), None);
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(shown);
        Box::pin(async {})
    }
}
