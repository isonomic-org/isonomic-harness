// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fake passes the switch suite, and two broken fakes fail it where
//! they break it.

use super::*;
use harness_core::access::grant_effect;

/// The in-memory grants, driven as the suite asks.
struct Bench(MemoryGrants);

impl SwitchBench for Bench {
    fn grants(&self) -> &dyn Grants {
        &self.0
    }
    fn set(&self, app: &AppId, switch: &Switch, on: bool, kind: AppKindHint) -> Result<(), String> {
        self.0.set_switch(app, switch, on, kind)
    }
    fn remember(&self, session: &SessionId, _tool: &str, scope: &Scope) {
        keep(&self.0, session, scope);
    }
}

/// A session answer for app `chat`, as the host keeps it.
fn keep(g: &MemoryGrants, session: &SessionId, scope: &Scope) {
    let effect = grant_effect(Some(&scope.kind), &[]).unwrap();
    let app = AppId::from("chat");
    g.remember(&app, session, &effect, scope, &Remember::Session);
}

// T-PRM-04-2, T-PRM-09-3, T-PRM-12-1: suite cases 6, 5 and 2.
#[test]
fn memory_grants_pass_the_switch_suite() {
    assert_eq!(run(|| Bench(MemoryGrants::default())), CASES.len());
    assert_eq!(CASES.len(), 7);
}

// T-PRM-09-3
#[test]
fn revoking_clears_session_answers() {
    let (app, s1) = (AppId::from("chat"), SessionId::from("s1"));
    let f1 = scope(ScopeKind::Folder, "f1", "Design");
    let grant = Standing {
        app: app.clone(),
        effect: Effect::ModifiesData,
        scope: f1.clone(),
        ask_first: true,
    };
    let g = MemoryGrants::new(vec![grant.clone()]);
    let write = Effect::ModifiesData;
    g.remember(&app, &s1, &write, &f1, &Remember::Session);
    assert_eq!(g.check(&app, &s1, &write, &f1), GrantAnswer::Allow);
    g.revoke(&app, &f1);
    g.issue(grant);
    assert_eq!(g.check(&app, &s1, &write, &f1), GrantAnswer::Ask);
}

#[test]
fn deny_rules_are_kept_in_order_within_the_limits() {
    let (app, other) = (AppId::from("chat"), AppId::from("notes"));
    let g = MemoryGrants::default();
    g.deny(&app, DenyRule::new("run_command", "git push*"))
        .unwrap();
    g.deny(&app, DenyRule::new("*", "*/secret/*")).unwrap();
    let got = g.denies(&app);
    assert_eq!(got[0].pattern, "git push*");
    assert_eq!(got[1].tool, "*");
    assert!(g.denies(&other).is_empty());
    let bad = g.deny(&app, DenyRule::new("run_command", ""));
    assert_eq!(
        bad.unwrap_err(),
        "a deny pattern must have 1 to 200 characters"
    );
    for n in 0..62 {
        g.deny(&app, DenyRule::new("t", &format!("p{n}"))).unwrap();
    }
    let full = g.deny(&app, DenyRule::new("t", "one more"));
    assert_eq!(full.unwrap_err(), "too many deny rules (the limit is 64)");
}

/// Turns `control` on without `screen`.
struct ControlAlone(MemoryGrants);

impl SwitchBench for ControlAlone {
    fn grants(&self) -> &dyn Grants {
        &self.0
    }
    fn set(&self, app: &AppId, switch: &Switch, on: bool, kind: AppKindHint) -> Result<(), String> {
        if on && *switch == Switch::Control {
            for g in switch_grants(app, switch) {
                self.0.issue(g);
            }
            return Ok(());
        }
        self.0.set_switch(app, switch, on, kind)
    }
    fn remember(&self, session: &SessionId, _tool: &str, scope: &Scope) {
        keep(&self.0, session, scope);
    }
}

#[test]
#[should_panic(expected = "control_needs_screen")]
fn a_service_that_turns_control_on_alone_fails() {
    run(|| ControlAlone(MemoryGrants::default()));
}

/// Answers `Allow` for an `app` scope once a session answer is kept.
struct AllowsApps(MemoryGrants, Mutex<Vec<(SessionId, Scope)>>);

impl Grants for AllowsApps {
    fn held(&self, app: &AppId, session: &SessionId) -> Vec<HeldGrant> {
        self.0.held(app, session)
    }
    fn check(&self, app: &AppId, s: &SessionId, e: &Effect, scope: &Scope) -> GrantAnswer {
        let kept = lock(&self.1).iter().any(|(k, sc)| k == s && sc == scope);
        let kept = kept && scope.kind == ScopeKind::App;
        match kept {
            true => GrantAnswer::Allow,
            false => self.0.check(app, s, e, scope),
        }
    }
    fn remember(&self, app: &AppId, s: &SessionId, e: &Effect, scope: &Scope, how: &Remember) {
        self.0.remember(app, s, e, scope, how);
    }
    fn forget(&self, sessions: &[SessionId]) {
        self.0.forget(sessions);
    }
    fn switch(&self, app: &AppId, switch: &Switch) -> SwitchState {
        self.0.switch(app, switch)
    }
}

impl SwitchBench for AllowsApps {
    fn grants(&self) -> &dyn Grants {
        self
    }
    fn set(&self, app: &AppId, switch: &Switch, on: bool, kind: AppKindHint) -> Result<(), String> {
        self.0.set_switch(app, switch, on, kind)
    }
    fn remember(&self, session: &SessionId, _tool: &str, scope: &Scope) {
        lock(&self.1).push((session.clone(), scope.clone()));
        keep(&self.0, session, scope);
    }
}

#[test]
#[should_panic(expected = "app_grant_always_answers_ask")]
fn a_service_that_allows_an_app_after_an_answer_fails() {
    run(|| AllowsApps(MemoryGrants::default(), Mutex::default()));
}

#[test]
fn turning_a_switch_off_counts_a_revoke_that_turning_it_on_keeps() {
    let g = MemoryGrants::default();
    let app = AppId::from("chat");
    let own = AppKindHint::FirstParty;
    let screen = switch_grants(&app, &Switch::Screen).remove(0).scope;
    assert_eq!(g.revoked(&app, &screen), 0);
    g.set_switch(&app, &Switch::Screen, true, own).unwrap();
    assert_eq!(g.revoked(&app, &screen), 0, "nothing stood to revoke");
    g.set_switch(&app, &Switch::Screen, false, own).unwrap();
    g.set_switch(&app, &Switch::Screen, true, own).unwrap();
    assert_eq!(g.revoked(&app, &screen), 1);
    assert_eq!(g.revoked(&AppId::from("notes"), &screen), 0);
}
