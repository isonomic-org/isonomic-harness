// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The revoking rule, for an implementation that can issue and revoke
//! grants: `make` builds one holding these standing grants, `issue` and
//! `revoke` act as the person does in their settings.

use super::*;
use crate::suite::step;
use harness_core::contract::{check_tally, Tally};

/// The number of cases [`tally`] runs.
pub const CASES: usize = 3;

/// Run the suite; panics on the first broken rule, with its case's name
/// first, and when a case did not run.
pub fn run<G: Grants>(
    make: impl Fn(Vec<Standing>) -> G,
    issue: impl Fn(&G, Standing),
    revoke: impl Fn(&G, &AppId, &Scope),
) {
    let t = tally(make, issue, revoke);
    check_tally(&t, CASES, &[]).unwrap_or_else(|e| panic!("revoking contract: {e}"));
}

/// Every case of the suite, counted; panics on the first broken rule,
/// with its case's name first. A case goes on from what the one before
/// it left.
pub fn tally<G: Grants>(
    make: impl Fn(Vec<Standing>) -> G,
    issue: impl Fn(&G, Standing),
    revoke: impl Fn(&G, &AppId, &Scope),
) -> Tally {
    let mut t = Tally::new();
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
    t.case("revoked_then_issued_again_every_session_asks_again", || {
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
    });

    let (any, site, outward) = step(
        &mut t,
        "a_grant_on_every_site_revoking_it_clears_the_approvals_on",
        || {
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
            (any, site, outward)
        },
    );

    t.case(
        "a_grant_on_one_site_revoked_while_the_grant_on_every_site",
        || {
            // A grant on one site revoked while the grant on every site stays:
            // the approval on that site is cleared, and the site asks again.
            let g = make(vec![outward(&any), outward(&site)]);
            g.remember(&app, &s1, &Effect::ActsOutward, &site, &Remember::Session);
            revoke(&g, &app, &site);
            assert_eq!(
                g.check(&app, &s1, &Effect::ActsOutward, &site),
                GrantAnswer::Ask
            );
        },
    );
    t
}
