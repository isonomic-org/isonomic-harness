// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session on the preset version its caller checked.
//!
//! The engine reads a preset, checks what it may run (its models above
//! all), then creates the session. A new version stored in between would
//! run unchecked. `create_session_at` names the version that was checked:
//! the session runs on exactly that version, and is refused when the
//! preset has moved on, so the caller can check the new one first.

use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

impl crate::host::Host {
    /// Create a session on `preset` at `at.version`, as
    /// [`create_session`](Self::create_session) does on the latest. When
    /// the preset's latest version for the caller is another one, or there
    /// is no such version, nothing is created: `InvalidInput` names the
    /// version that is current, and `NotFound` means there is none.
    pub fn create_session_at(
        &self,
        caller: &Caller,
        at: &PresetRef,
        opts: CreateOptions,
    ) -> Fut<'_, SessionId> {
        let (caller, at) = (caller.clone(), at.clone());
        Box::pin(async move {
            let latest = self
                .0
                .preset(&caller.owner(), &at.id, None)
                .ok_or(HostError::NotFound)?;
            let current = latest.reference.version;
            if current != at.version {
                return Err(HostError::InvalidInput(format!(
                    "The preset {} is at version {current}, not {}.",
                    at.id, at.version
                )));
            }
            self.create_with(&caller, &at.id, Some(at.version), opts)
                .await
        })
    }
}
