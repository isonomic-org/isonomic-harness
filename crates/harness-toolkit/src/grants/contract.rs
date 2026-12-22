// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The grants contract: every [`Grants`] implementation passes it, the fake
//! here and the engine's. `make` builds one holding exactly these standing
//! grants.

use super::*;
use crate::suite::step;
use harness_core::contract::{check_tally, Tally};

fn folder(id: &str) -> Scope {
    Scope {
        kind: ScopeKind::Folder,
        id: id.into(),
        label: id.into(),
    }
}

/// The number of cases [`tally`] runs.
pub const CASES: usize = 8;

/// Run the suite; panics on the first broken rule, with its case's name
/// first, and when a case did not run.
pub fn run<G: Grants>(make: impl Fn(Vec<Standing>) -> G) {
    let t = tally(make);
    check_tally(&t, CASES, &[]).unwrap_or_else(|e| panic!("grants contract: {e}"));
}

/// Every case of the suite, counted; panics on the first broken rule,
/// with its case's name first. A case goes on from what the one before
/// it left.
pub fn tally<G: Grants>(make: impl Fn(Vec<Standing>) -> G) -> Tally {
    let mut t = Tally::new();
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

    t.case("nothing_issued_deny_readably_and_nothing_held", || {
        // Nothing issued: deny, readably, and nothing held.
        let g = make(vec![]);
        assert!(
            matches!(g.check(&app, &s1, &read, &design), GrantAnswer::Deny(r) if !r.is_empty())
        );
        assert!(g.held(&app, &s1).is_empty());
    });

    let g = step(
        &mut t,
        "a_read_and_write_folder_read_without_asking_write_asking",
        || {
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
            g
        },
    );

    t.case(
        "once_changes_nothing_this_session_covers_the_same_effect_and",
        || {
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
        },
    );

    t.case(
        "the_empty_session_id_has_no_approvals_the_standing_answer",
        || {
            // The empty session id has no approvals: the standing answer alone.
            let standing = SessionId::from("");
            assert_eq!(g.check(&app, &standing, &write, &design), GrantAnswer::Ask);
            assert_eq!(g.check(&app, &standing, &read, &design), GrantAnswer::Allow);
        },
    );

    t.case(
        "a_session_approval_with_no_standing_grant_behind_it_allows",
        || {
            // A session approval with no standing grant behind it allows nothing.
            g.remember(&app, &s1, &write, &notes, &Remember::Session);
            assert!(matches!(
                g.check(&app, &s1, &write, &notes),
                GrantAnswer::Deny(_)
            ));
            assert_eq!(g.held(&app, &s1).len(), 3);
        },
    );

    t.case("purge_takes_the_session_s_approvals_with_it", || {
        // Purge takes the session's approvals with it.
        g.forget(std::slice::from_ref(&s1));
        assert_eq!(g.check(&app, &s1, &write, &design), GrantAnswer::Ask);
    });

    t.case("always_issues_the_grant_again_without_ask_first", || {
        // Always issues the grant again without "ask first".
        g.remember(&app, &s1, &write, &design, &Remember::Always);
        assert_eq!(g.check(&app, &s2, &write, &design), GrantAnswer::Allow);
    });

    t.case(
        "a_grant_on_every_site_covers_each_site_asking_first",
        || {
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
        },
    );
    t
}
