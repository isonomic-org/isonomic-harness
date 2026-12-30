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
        let mut cfg = cfg
            .with_tool_calls(caps.tools)
            .with_reasoning(caps.reasoning)
            .with_context(caps.context_tokens)
            .with_rate(caps.tokens_per_kchar)
            .with_vision(caps.vision);
        cfg.polish_rates = caps.read_mtps.zip(caps.write_mtps);
        cfg
    }
}

/// The registry row of a session created now from `preset`.
pub(crate) fn new_meta(
    id: &SessionId,
    app: AppId,
    preset: &harness_preset::Preset,
    model: Option<String>,
    parent: Option<ParentRef>,
    now: Millis,
) -> harness_log::SessionMeta {
    harness_log::SessionMeta {
        id: id.clone(),
        app,
        class: preset.class.clone(),
        preset: preset.reference.clone(),
        title: None,
        status: Status::Active,
        archived: false,
        forked_from: None,
        created_at: now,
        updated_at: now,
        model,
        parent,
    }
}

/// The preset's policy as a session's start records it.
pub(crate) fn policy_of(p: &harness_preset::PolicySettings) -> harness_core::StartPolicy {
    harness_core::StartPolicy {
        autonomy: autonomy_word(p.policy.autonomy).to_owned(),
        allow_outward: p.policy.allow_outward.clone(),
        deny: p.deny.clone(),
    }
}

/// An autonomy level's word.
pub(crate) fn autonomy_word(a: harness_policy::Autonomy) -> &'static str {
    match a {
        harness_policy::Autonomy::Strict => "strict",
        harness_policy::Autonomy::Supervised => "supervised",
        harness_policy::Autonomy::Trusted => "trusted",
    }
}

/// The autonomy a loaded session runs on: the level its start recorded
/// (else its preset's), never looser than the host's ceiling.
pub(crate) fn loaded_autonomy(
    id: &SessionId,
    events: &[SessionEvent],
    preset: harness_policy::Autonomy,
    ceiling: harness_policy::Autonomy,
) -> harness_policy::Autonomy {
    use harness_policy::Autonomy::*;
    let logged = events.iter().find_map(|e| match &e.event {
        Event::SessionStart(s) if &e.session == id => s.policy.as_ref(),
        _ => None,
    });
    let level = match logged.map(|p| p.autonomy.as_str()) {
        Some("strict") => Strict,
        Some("supervised") => Supervised,
        Some("trusted") => Trusted,
        // An unknown word is read as the strictest.
        Some(_) => Strict,
        None => preset,
    };
    level.stricter(ceiling)
}

#[cfg(test)]
mod policy_tests {
    use super::*;
    use harness_policy::Autonomy::*;

    fn start(policy: Option<&str>) -> Vec<SessionEvent> {
        let line = match policy {
            Some(a) => format!(
                r#"{{"session":"ses_1","seq":1,"at":1,"type":"session.start","class":"interactive","app":"chat","principal":{{"kind":"user"}},"preset":{{"id":"chat","version":1}},"policy":{{"autonomy":"{a}"}}}}"#
            ),
            None => r#"{"session":"ses_1","seq":1,"at":1,"type":"session.start","class":"interactive","app":"chat","principal":{"kind":"user"},"preset":{"id":"chat","version":1}}"#.to_owned(),
        };
        vec![serde_json::from_str(&line).unwrap()]
    }

    // T-PRM-28-2
    #[test]
    fn a_loaded_session_runs_on_the_stricter_of_its_record_and_the_ceiling() {
        let id = SessionId::from("ses_1");
        let load = |p, preset, ceiling| loaded_autonomy(&id, &start(p), preset, ceiling);
        assert_eq!(load(Some("trusted"), Trusted, Supervised), Supervised);
        assert_eq!(load(Some("strict"), Trusted, Trusted), Strict);
        assert_eq!(load(Some("supervised"), Strict, Trusted), Supervised);
        assert_eq!(load(Some("loose"), Trusted, Trusted), Strict);
        assert_eq!(load(None, Trusted, Supervised), Supervised);
        assert_eq!(load(None, Strict, Trusted), Strict);
    }
}
