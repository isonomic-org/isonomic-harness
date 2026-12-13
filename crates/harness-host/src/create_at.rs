// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session on the preset version its caller checked.
//!
//! The engine reads a preset, checks what it may run (its models above
//! all), then creates the session. A new version stored in between would
//! run unchecked. `create_session_at` names the version that was checked:
//! the session runs on exactly that version, and is refused when the
//! preset has moved on, so the caller can check the new one first.
//! `session_preset` gives back the preset a session runs on, for a check
//! made later in the session.

use crate::types::*;
use harness_core::future::BoxFuture;
use harness_core::*;

type Fut<'a, T> = BoxFuture<'a, Result<T, HostError>>;

impl crate::host::Host {
    /// Create a session on `checked`, the preset the caller read with
    /// [`get_preset`](Self::get_preset) and checked, as
    /// [`create_session`](Self::create_session) does on the latest. When
    /// the preset the caller would get now is another one (a newer
    /// version, or an app's own preset kept under a built-in's id),
    /// nothing is created: `InvalidInput` says which is current. The
    /// session runs on the host's own copy of the one that was checked.
    pub fn create_session_at(
        &self,
        caller: &Caller,
        checked: &StoredPreset,
        opts: CreateOptions,
    ) -> Fut<'_, SessionId> {
        let (caller, checked) = (caller.clone(), checked.clone());
        Box::pin(async move {
            let id = &checked.reference.id;
            self.0.read_presets().await?;
            let at = self.0.removals();
            let latest = self
                .0
                .preset(&caller.owner(), id, None)
                .ok_or(HostError::NotFound)?;
            if latest.reference != checked.reference || latest.owner != checked.owner {
                let whose = match &latest.owner {
                    Some(app) => format!("{app}'s"),
                    None => "the built-in".into(),
                };
                return Err(HostError::InvalidInput(format!(
                    "The preset {id} is now {whose} version {}, not the one checked.",
                    latest.reference.version
                )));
            }
            self.create_with(&caller, id, Some((latest, at)), opts)
                .await
        })
    }

    /// The preset `session` runs on, as it runs: the version it was
    /// created with, also after a restart, and the model picked for it in
    /// place of the preset's reply model (its title model is the
    /// preset's). A check made during
    /// the session (a turn's models, say) reads this, not the latest
    /// stored version. The owner app and the shell may read it.
    pub fn session_preset(
        &self,
        caller: &Caller,
        session: &SessionId,
    ) -> Fut<'_, harness_preset::Preset> {
        let (me, caller, session) = (self.0.clone(), caller.clone(), session.clone());
        Box::pin(async move {
            let slot = me.load(&caller, &session).await?;
            Ok(slot.cfg.preset.clone())
        })
    }
}
