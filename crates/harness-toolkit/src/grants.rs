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

use harness_core::access::{GrantAnswer, HeldGrant, Scope};
use harness_core::*;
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
}

fn covers(grant: &Scope, scope: &Scope) -> bool {
    grant.kind == scope.kind && (grant.id == "*" || grant.id == scope.id)
}

impl MemoryGrants {
    /// With these standing grants.
    pub fn new(standing: Vec<Standing>) -> Self {
        Self {
            standing: Mutex::new(standing),
            approvals: Mutex::default(),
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
        standing.retain(|g| !(&g.app == app && same(&g.scope)));
        approvals.retain(|(_, a, _, sc)| !(a == app && covers(scope, sc)));
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Grants for MemoryGrants {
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
        if approved || matching.iter().any(|g| !g.ask_first) {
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
}

/// The grants contract: every [`Grants`] implementation passes it, the fake
/// here and the engine's. `make` builds one holding exactly these standing
/// grants.
pub mod contract {
    use super::*;

    fn folder(id: &str) -> Scope {
        Scope {
            kind: ScopeKind::Folder,
            id: id.into(),
            label: id.into(),
        }
    }

    /// Run the suite; panics on the first broken rule.
    pub fn run<G: Grants>(make: impl Fn(Vec<Standing>) -> G) {
        let (app, other) = (AppId::from("chat"), AppId::from("notes"));
        let (s1, s2) = (SessionId::from("s1"), SessionId::from("s2"));
        let (read, write) = (Effect::ReadsPrivateData, Effect::ModifiesData);
        let (design, notes) = (folder("design"), folder("notes"));
        let issued = |effect: &Effect, scope: &Scope, ask_first| Standing {
            app: app.clone(),
            effect: effect.clone(),
            scope: scope.clone(),
            ask_first,
        };

        // Nothing issued: deny, readably, and nothing held.
        let g = make(vec![]);
        assert!(
            matches!(g.check(&app, &s1, &read, &design), GrantAnswer::Deny(r) if !r.is_empty())
        );
        assert!(g.held(&app, &s1).is_empty());

        // A read-and-write folder: read without asking, write asking first,
        // for that app and that folder only.
        let g = make(vec![
            issued(&read, &design, false),
            issued(&write, &design, true),
        ]);
        assert_eq!(g.check(&app, &s1, &read, &design), GrantAnswer::Allow);
        assert_eq!(g.check(&app, &s1, &write, &design), GrantAnswer::Ask);
        assert!(matches!(
            g.check(&app, &s1, &read, &notes),
            GrantAnswer::Deny(_)
        ));
        assert!(matches!(
            g.check(&other, &s1, &read, &design),
            GrantAnswer::Deny(_)
        ));
        assert_eq!(g.held(&app, &s1).len(), 2);
        assert!(g.held(&other, &s1).is_empty());

        // Once changes nothing; this session covers the same effect and
        // scope in that session only (a fork has its own id).
        g.remember(&app, &s1, &write, &design, &Remember::Once);
        assert_eq!(g.check(&app, &s1, &write, &design), GrantAnswer::Ask);
        g.remember(&app, &s1, &write, &design, &Remember::Session);
        assert_eq!(g.check(&app, &s1, &write, &design), GrantAnswer::Allow);
        assert_eq!(g.check(&app, &s2, &write, &design), GrantAnswer::Ask);
        assert!(matches!(
            g.check(&app, &s1, &write, &notes),
            GrantAnswer::Deny(_)
        ));
        assert!(matches!(
            g.check(&app, &s1, &read, &notes),
            GrantAnswer::Deny(_)
        ));

        // The empty session id has no approvals: the standing answer alone.
        let standing = SessionId::from("");
        assert_eq!(g.check(&app, &standing, &write, &design), GrantAnswer::Ask);
        assert_eq!(g.check(&app, &standing, &read, &design), GrantAnswer::Allow);

        // A session approval with no standing grant behind it allows nothing.
        g.remember(&app, &s1, &write, &notes, &Remember::Session);
        assert!(matches!(
            g.check(&app, &s1, &write, &notes),
            GrantAnswer::Deny(_)
        ));
        assert_eq!(g.held(&app, &s1).len(), 3);

        // Purge takes the session's approvals with it.
        g.forget(std::slice::from_ref(&s1));
        assert_eq!(g.check(&app, &s1, &write, &design), GrantAnswer::Ask);

        // Always issues the grant again without "ask first".
        g.remember(&app, &s1, &write, &design, &Remember::Always);
        assert_eq!(g.check(&app, &s2, &write, &design), GrantAnswer::Allow);

        // A grant on every site covers each site, asking first.
        let any = Scope {
            kind: ScopeKind::Site,
            id: "*".into(),
            label: "any site".into(),
        };
        let site = Scope {
            kind: ScopeKind::Site,
            id: "example.org".into(),
            label: "example.org".into(),
        };
        let g = make(vec![issued(&Effect::ActsOutward, &any, true)]);
        assert_eq!(
            g.check(&app, &s1, &Effect::ActsOutward, &site),
            GrantAnswer::Ask
        );
        g.remember(&app, &s1, &Effect::ActsOutward, &site, &Remember::Session);
        assert_eq!(
            g.check(&app, &s1, &Effect::ActsOutward, &site),
            GrantAnswer::Allow
        );
        let elsewhere = Scope {
            id: "example.net".into(),
            label: "example.net".into(),
            ..site.clone()
        };
        assert_eq!(
            g.check(&app, &s1, &Effect::ActsOutward, &elsewhere),
            GrantAnswer::Ask
        );
    }
}

/// The revoking rule, for an implementation that can issue and revoke
/// grants: `make` builds one holding these standing grants, `issue` and
/// `revoke` act as the person does in their settings.
pub mod revoking {
    use super::*;

    /// Run the suite; panics on the first broken rule.
    pub fn run<G: Grants>(
        make: impl Fn(Vec<Standing>) -> G,
        issue: impl Fn(&G, Standing),
        revoke: impl Fn(&G, &AppId, &Scope),
    ) {
        let (app, other) = (AppId::from("chat"), AppId::from("notes"));
        let (s1, s2) = (SessionId::from("s1"), SessionId::from("s2"));
        let write = Effect::ModifiesData;
        let scope = |kind, id: &str| Scope {
            kind,
            id: id.into(),
            label: id.into(),
        };
        let (design, notes) = (
            scope(ScopeKind::Folder, "design"),
            scope(ScopeKind::Folder, "notes"),
        );
        let grant = |app: &AppId, scope: &Scope| Standing {
            app: app.clone(),
            effect: write.clone(),
            scope: scope.clone(),
            ask_first: true,
        };
        let g = make(vec![
            grant(&app, &design),
            grant(&app, &notes),
            grant(&other, &design),
        ]);
        for (a, s, sc) in [
            (&app, &s1, &design),
            (&app, &s2, &design),
            (&app, &s1, &notes),
            (&other, &s1, &design),
        ] {
            g.remember(a, s, &write, sc, &Remember::Session);
            assert_eq!(g.check(a, s, &write, sc), GrantAnswer::Allow);
        }
        // Revoked, then issued again: every session asks again.
        revoke(&g, &app, &design);
        assert!(matches!(
            g.check(&app, &s1, &write, &design),
            GrantAnswer::Deny(_)
        ));
        issue(&g, grant(&app, &design));
        assert_eq!(g.check(&app, &s1, &write, &design), GrantAnswer::Ask);
        assert_eq!(g.check(&app, &s2, &write, &design), GrantAnswer::Ask);
        let held = g.held(&app, &s1);
        assert!(
            held.iter().all(|h| h.scope != design || h.ask_first),
            "{held:?}"
        );
        // Approvals on other scopes, and other apps' approvals, stay.
        assert_eq!(g.check(&app, &s1, &write, &notes), GrantAnswer::Allow);
        assert_eq!(g.check(&other, &s1, &write, &design), GrantAnswer::Allow);

        // A grant on every site: revoking it clears the approvals on each
        // site it covered.
        let any = scope(ScopeKind::Site, "*");
        let site = scope(ScopeKind::Site, "example.org");
        let outward = |scope: &Scope| Standing {
            effect: Effect::ActsOutward,
            ..grant(&app, scope)
        };
        let g = make(vec![outward(&any)]);
        g.remember(&app, &s1, &Effect::ActsOutward, &site, &Remember::Session);
        assert_eq!(
            g.check(&app, &s1, &Effect::ActsOutward, &site),
            GrantAnswer::Allow
        );
        revoke(&g, &app, &any);
        issue(&g, outward(&any));
        assert_eq!(
            g.check(&app, &s1, &Effect::ActsOutward, &site),
            GrantAnswer::Ask
        );

        // A grant on one site revoked while the grant on every site stays:
        // the approval on that site is cleared, and the site asks again.
        let g = make(vec![outward(&any), outward(&site)]);
        g.remember(&app, &s1, &Effect::ActsOutward, &site, &Remember::Session);
        revoke(&g, &app, &site);
        assert_eq!(
            g.check(&app, &s1, &Effect::ActsOutward, &site),
            GrantAnswer::Ask
        );
    }
}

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
