// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a session starts with: the components an app offers, checked at
//! creation (`docs/components.md`), and what its log says it runs on when
//! it loads.

use crate::types::*;
use harness_core::components::Components;
use harness_core::*;

/// What `session.start` says a session runs on: its profile, its picked
/// model, the limits it was created with and the components its app
/// offered. All `None` when the log has no start.
pub(crate) type Started = (
    Option<Profile>,
    Option<String>,
    Option<StartLimits>,
    Option<Components>,
);

/// The session's [`Started`], from its log.
pub(crate) fn started(id: &SessionId, events: &[SessionEvent]) -> Started {
    let start = events.iter().find_map(|e| match &e.event {
        Event::SessionStart(s) if &e.session == id => Some(s),
        _ => None,
    });
    start.map_or_else(Started::default, |s| {
        (
            s.profile.clone(),
            s.model.clone(),
            s.limits,
            s.components.clone(),
        )
    })
}

/// The components a new session records: the app's set, checked, with
/// its catalog trimmed. A catalog joins the system prompt, so only a
/// first-party app may send one.
pub(crate) fn offered(
    caller: &Caller,
    set: Option<Components>,
) -> Result<Option<Components>, HostError> {
    let Some(mut set) = set else { return Ok(None) };
    set.check().map_err(HostError::InvalidInput)?;
    let first_party = matches!(
        &caller.scope,
        Scope::App {
            kind: AppKind::FirstParty,
            ..
        }
    );
    if set.catalog.is_some() && !first_party {
        let only = "Only a first-party app may send a component catalog.";
        return Err(HostError::InvalidInput(only.into()));
    }
    set.catalog = set.catalog_text().map(str::to_owned);
    Ok(Some(set))
}
