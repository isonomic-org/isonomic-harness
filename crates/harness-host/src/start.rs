// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a session starts with: the components an app offers, checked at
//! creation (`docs/components.md`), what its log says it runs on when it
//! loads, and what its model can do.

use crate::host::Inner;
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

impl Inner {
    /// `cfg` for the model the session runs on: the picked model's name,
    /// if there is one, the context size of whichever model it is, so
    /// compaction fits the model's real window and not only the preset's
    /// budget, and the tokens its tokenizer counts per 1,000 letters, when
    /// measured.
    pub(crate) fn model_config(
        &self,
        cfg: harness_loop::Config,
        model: Option<&str>,
    ) -> harness_loop::Config {
        let cfg = cfg.with_model(model);
        let caps = self.deps.model.caps(&cfg.preset.model.id);
        cfg.with_tool_calls(caps.tools)
            .with_reasoning(caps.reasoning)
            .with_context(caps.context_tokens)
            .with_rate(caps.tokens_per_kchar)
    }
}
