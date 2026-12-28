// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Grants: which app may apply which effect to which scope, asking first or
//! not. The identity library issues and checks them in the engine; the
//! harness sees them through [`Grants`], with [`MemoryGrants`] as the fake
//! and [`contract`] as the suite every implementation passes
//! (`docs/kits.md`).
//!
//! The host checks to decide whether to ask; the engine's service checks
//! again at the moment of the operation, and that second check is the one
//! that protects the person.

use harness_core::access::{DenyRule, GrantAnswer, HeldGrant, Scope};
use harness_core::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

/// Grants as the harness sees them.
pub trait Grants: Send + Sync {
    /// Which effects on which scopes the session can use at all: feeds the
    /// offer rule and the context line.
    fn held(&self, app: &AppId, session: &SessionId) -> Vec<HeldGrant>;

    /// Allow, ask, or deny with a reason, for `effect` (the tool's act) on
    /// `scope`. For the empty session id, which no session has, the answer
    /// is the standing grants' alone: the host asks that to tell a
    /// standing allow from a session approval.
    fn check(
        &self,
        app: &AppId,
        session: &SessionId,
        effect: &Effect,
        scope: &Scope,
    ) -> GrantAnswer;

    /// A person approved with "this session" or "always". The host calls it
    /// only after a decision that carried a verified user-action token.
    /// `Once` changes nothing. A session approval answers a standing grant's
    /// "ask first"; it never outlives that grant: revoking the grant
    /// clears the approvals based on it, so issuing the grant again asks
    /// again.
    fn remember(
        &self,
        app: &AppId,
        session: &SessionId,
        effect: &Effect,
        scope: &Scope,
        how: &Remember,
    );

    /// These sessions were purged: their session approvals go with them.
    fn forget(&self, sessions: &[SessionId]);

    /// The person's own deny rules for an app, read at each call.
    fn denies(&self, _app: &AppId) -> Vec<DenyRule> {
        Vec::new()
    }

    /// Where a switch stands for an app. An engine without switches
    /// answers `NotAsked`, and holds no grant a sense tool needs.
    fn switch(&self, _app: &AppId, _switch: &Switch) -> SwitchState {
        SwitchState::NotAsked
    }

    /// How many times the app's standing grants on `scope` (its kind and
    /// id) were revoked, a switch turned off included. A host reads it
    /// when a capture starts and ends the capture once it moved, even
    /// when the grant was issued again since. An engine that keeps no
    /// count answers 0: then only `check` tells.
    fn revoked(&self, _app: &AppId, _scope: &Scope) -> u64 {
        0
    }
}

/// A standing grant, as issued: `scope.id` of `*` covers every scope of its
/// kind (the web grant's "act on any site").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    /// The app it is for.
    pub app: AppId,
    /// The act it allows, as an effect.
    pub effect: Effect,
    /// What it covers.
    pub scope: Scope,
    /// Marked "ask first".
    pub ask_first: bool,
}

/// In-memory grants: standing grants and per-session approvals.
#[derive(Debug, Default)]
pub struct MemoryGrants {
    standing: Mutex<Vec<Standing>>,
    approvals: Mutex<Vec<(SessionId, AppId, Effect, Scope)>>,
    /// The person's deny rules, per app, in the order added.
    denies: Mutex<Vec<(AppId, DenyRule)>>,
    /// The switches the person set, per app.
    switches: Mutex<Vec<(AppId, Switch, bool)>>,
    /// How many times each app's grants on a scope kind and id were revoked.
    revokes: Mutex<BTreeMap<RevokeKey, u64>>,
}

/// An app's grants on one scope kind and id.
type RevokeKey = (AppId, ScopeKind, String);

fn revoke_key(app: &AppId, scope: &Scope) -> RevokeKey {
    (app.clone(), scope.kind.clone(), scope.id.clone())
}

fn covers(grant: &Scope, scope: &Scope) -> bool {
    grant.kind == scope.kind && (grant.id == "*" || grant.id == scope.id)
}

impl MemoryGrants {
    /// With these standing grants.
    pub fn new(standing: Vec<Standing>) -> Self {
        Self {
            standing: Mutex::new(standing),
            ..Self::default()
        }
    }

    /// Issue a standing grant.
    pub fn issue(&self, grant: Standing) {
        lock(&self.standing).push(grant);
    }

    /// Revoke every standing grant of `app` on `scope`, and every session
    /// approval of `app` resting on it: issuing the grant again starts
    /// from asking, with no earlier approval coming back.
    /// Both are held together, in the order `held` and `check` take them,
    /// so no check sees the grant gone and its approvals still there.
    pub fn revoke(&self, app: &AppId, scope: &Scope) {
        let same = |g: &Scope| g.kind == scope.kind && g.id == scope.id;
        let mut standing = lock(&self.standing);
        let mut approvals = lock(&self.approvals);
        let before = standing.len();
        standing.retain(|g| !(&g.app == app && same(&g.scope)));
        approvals.retain(|(_, a, _, sc)| !(a == app && covers(scope, sc)));
        if standing.len() < before {
            *lock(&self.revokes)
                .entry(revoke_key(app, scope))
                .or_default() += 1;
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Grants for MemoryGrants {
    fn revoked(&self, app: &AppId, scope: &Scope) -> u64 {
        let revokes = lock(&self.revokes);
        revokes.get(&revoke_key(app, scope)).copied().unwrap_or(0)
    }

    fn held(&self, app: &AppId, session: &SessionId) -> Vec<HeldGrant> {
        let mut out: Vec<HeldGrant> = lock(&self.standing)
            .iter()
            .filter(|g| &g.app == app)
            .map(|g| HeldGrant {
                effect: g.effect.clone(),
                scope: g.scope.clone(),
                ask_first: g.ask_first,
            })
            .collect();
        let standing = lock(&self.standing);
        for (s, a, effect, scope) in lock(&self.approvals).iter() {
            let backed = standing
                .iter()
                .any(|g| &g.app == app && &g.effect == effect && covers(&g.scope, scope));
            if s == session && a == app && backed {
                out.push(HeldGrant {
                    effect: effect.clone(),
                    scope: scope.clone(),
                    ask_first: false,
                });
            }
        }
        out
    }

    fn check(
        &self,
        app: &AppId,
        session: &SessionId,
        effect: &Effect,
        scope: &Scope,
    ) -> GrantAnswer {
        let standing = lock(&self.standing);
        let matching: Vec<&Standing> = standing
            .iter()
            .filter(|g| &g.app == app && &g.effect == effect && covers(&g.scope, scope))
            .collect();
        let approved = !matching.is_empty()
            && lock(&self.approvals)
                .iter()
                .any(|(s, a, e, sc)| s == session && a == app && e == effect && sc == scope);
        // An action in another app always asks: nothing remembered or
        // standing turns it into an allow.
        let asks_always = scope.kind == ScopeKind::App;
        if !asks_always && (approved || matching.iter().any(|g| !g.ask_first)) {
            GrantAnswer::Allow
        } else if !matching.is_empty() {
            GrantAnswer::Ask
        } else {
            GrantAnswer::Deny(format!("No permission covers {}.", scope.label))
        }
    }

    fn remember(
        &self,
        app: &AppId,
        session: &SessionId,
        effect: &Effect,
        scope: &Scope,
        how: &Remember,
    ) {
        match how {
            Remember::Session => lock(&self.approvals).push((
                session.clone(),
                app.clone(),
                effect.clone(),
                scope.clone(),
            )),
            Remember::Always => self.issue(Standing {
                app: app.clone(),
                effect: effect.clone(),
                scope: scope.clone(),
                ask_first: false,
            }),
            _ => {}
        }
    }

    fn forget(&self, sessions: &[SessionId]) {
        lock(&self.approvals).retain(|(s, ..)| !sessions.contains(s));
    }

    fn denies(&self, app: &AppId) -> Vec<DenyRule> {
        let rules = lock(&self.denies);
        rules
            .iter()
            .filter(|(a, _)| a == app)
            .map(|(_, r)| r.clone())
            .collect()
    }

    fn switch(&self, app: &AppId, switch: &Switch) -> SwitchState {
        let set = lock(&self.switches);
        match set.iter().find(|(a, s, _)| a == app && s == switch) {
            Some((.., true)) => SwitchState::On,
            Some((.., false)) => SwitchState::Off,
            None => SwitchState::NotAsked,
        }
    }
}

/// The grants contract: every [`Grants`] implementation passes it, the fake
/// here and the engine's. `make` builds one holding exactly these standing
/// grants.
pub mod contract;

/// The revoking rule, for an implementation that can issue and revoke
/// grants: `make` builds one holding these standing grants, `issue` and
/// `revoke` act as the person does in their settings.
pub mod revoking;

/// The switches of the senses and the person's deny rules: what each
/// switch issues, and [`switches::run`], the suite every grants service
/// with switches passes.
pub mod switches;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fake_passes_the_contract() {
        contract::run(MemoryGrants::new);
        revoking::run(MemoryGrants::new, MemoryGrants::issue, MemoryGrants::revoke);
    }

    #[test]
    fn revoking_a_grant_ends_the_session_approvals_on_it() {
        let (app, s1) = (AppId::from("chat"), SessionId::from("s1"));
        let design = Scope {
            kind: ScopeKind::Folder,
            id: "design".into(),
            label: "design".into(),
        };
        let g = MemoryGrants::new(vec![Standing {
            app: app.clone(),
            effect: Effect::ModifiesData,
            scope: design.clone(),
            ask_first: true,
        }]);
        g.remember(
            &app,
            &s1,
            &Effect::ModifiesData,
            &design,
            &Remember::Session,
        );
        assert_eq!(
            g.check(&app, &s1, &Effect::ModifiesData, &design),
            GrantAnswer::Allow
        );
        g.revoke(&app, &design);
        assert!(matches!(
            g.check(&app, &s1, &Effect::ModifiesData, &design),
            GrantAnswer::Deny(_)
        ));
        assert!(g.held(&app, &s1).is_empty());
    }
}
