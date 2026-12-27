// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The switches of the senses and the person's deny rules. A switch is
//! turned on per app by the person; it issues the grants its sense tools
//! need, and turning it off revokes them through the same code as a
//! revoke, so what was remembered on them goes too. An action in another
//! app (scope kind `app`) is never allowed without asking.

use super::*;
use crate::suite::step;
use harness_core::access::deny_limits;
use harness_core::contract::{check_tally, Tally};

/// Whether the app is Isonomic's own. The toolkit does not depend on the
/// policy crate, so the caller says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppKindHint {
    /// One of Isonomic's own apps.
    FirstParty,
    /// A View or a third-party app.
    Other,
}

/// The refusal for an app that is not Isonomic's own.
pub const NOT_OWN: &str = "Only Isonomic's own apps can use this.";
/// The refusal for `control` while `screen` is not on.
pub const SCREEN_FIRST: &str = "Turn on screen reading first.";

fn scope(kind: ScopeKind, id: &str, label: &str) -> Scope {
    Scope {
        kind,
        id: id.into(),
        label: label.into(),
    }
}

/// The grants each switch issues while it is on.
pub fn switch_grants(app: &AppId, switch: &Switch) -> Vec<Standing> {
    let (effect, scope, ask_first) = match switch {
        Switch::Screen => (
            Effect::ReadsPrivateData,
            scope(ScopeKind::Screen, "apps", "the screen"),
            false,
        ),
        Switch::Control => (
            Effect::ActsOutward,
            scope(ScopeKind::App, "*", "other apps"),
            true,
        ),
        Switch::Microphone => (
            Effect::ReadsPrivateData,
            scope(ScopeKind::Audio, "mic", "the microphone"),
            false,
        ),
        Switch::SystemAudio => (
            Effect::ReadsPrivateData,
            scope(ScopeKind::Audio, "system", "the computer's sound"),
            false,
        ),
        Switch::Typing => (
            Effect::ModifiesData,
            scope(ScopeKind::Typing, "cursor", "typing at the cursor"),
            false,
        ),
        Switch::Other(_) => return Vec::new(),
    };
    vec![Standing {
        app: app.clone(),
        effect,
        scope,
        ask_first,
    }]
}

impl MemoryGrants {
    /// Turn a switch on or off for an app, as the person would. On issues
    /// the switch's grants; off revokes them and what was remembered on
    /// them. Turning `screen` off turns `control` off. The error is one
    /// sentence for the person.
    pub fn set_switch(
        &self,
        app: &AppId,
        switch: &Switch,
        on: bool,
        kind: AppKindHint,
    ) -> Result<(), String> {
        if kind == AppKindHint::Other {
            return Err(NOT_OWN.into());
        }
        if on && *switch == Switch::Control && self.switch(app, &Switch::Screen) != SwitchState::On
        {
            return Err(SCREEN_FIRST.into());
        }
        if !on && *switch == Switch::Screen {
            self.set_switch(app, &Switch::Control, false, kind)?;
        }
        for grant in switch_grants(app, switch) {
            self.revoke(app, &grant.scope);
            if on {
                self.issue(grant);
            }
        }
        let mut set = lock(&self.switches);
        set.retain(|(a, s, _)| !(a == app && s == switch));
        set.push((app.clone(), switch.clone(), on));
        Ok(())
    }

    /// Add a deny rule for an app, within the limits.
    pub fn deny(&self, app: &AppId, rule: DenyRule) -> Result<(), String> {
        let mut rules = self.denies(app);
        rules.push(rule.clone());
        deny_limits::validate(&rules)?;
        lock(&self.denies).push((app.clone(), rule));
        Ok(())
    }
}

/// A grants service with switches, as the suite drives it.
pub trait SwitchBench {
    /// The service.
    fn grants(&self) -> &dyn Grants;
    /// Set a switch as the person does.
    fn set(&self, app: &AppId, switch: &Switch, on: bool, kind: AppKindHint) -> Result<(), String>;
    /// A person allowed `tool` on `scope` for the session.
    fn remember(&self, session: &SessionId, tool: &str, scope: &Scope);
}

/// The cases of [`run`], in order.
pub const CASES: &[&str] = &[
    "each_switch_issues_exactly_its_grants",
    "control_needs_screen",
    "screen_off_turns_control_off",
    "other_apps_are_refused_every_switch",
    "off_revokes_and_clears_what_was_remembered",
    "app_grant_always_answers_ask",
    "a_switch_never_asked_reports_not_asked",
];

const ALL: [Switch; 5] = [
    Switch::Screen,
    Switch::Control,
    Switch::Microphone,
    Switch::SystemAudio,
    Switch::Typing,
];

/// Run the suite on fresh benches; panics on the first broken rule with
/// its case's name first. Returns how many cases ran.
pub fn run<B: SwitchBench>(make: impl Fn() -> B) -> usize {
    let t = tally(make);
    check_tally(&t, CASES.len(), &[]).unwrap_or_else(|e| panic!("switches contract: {e}"));
    CASES.len()
}

fn held_on(b: &dyn Grants, app: &AppId, kind: ScopeKind) -> Vec<HeldGrant> {
    let none = SessionId::from("");
    b.held(app, &none)
        .into_iter()
        .filter(|h| h.scope.kind == kind)
        .collect()
}

fn tally<B: SwitchBench>(make: impl Fn() -> B) -> Tally {
    let mut t = Tally::new();
    let app = AppId::from("chat");
    let own = AppKindHint::FirstParty;
    let s1 = SessionId::from("s1");
    t.case(CASES[0], || {
        for switch in ALL {
            let b = make();
            if switch == Switch::Control {
                b.set(&app, &Switch::Screen, true, own).unwrap();
            }
            let before = b.grants().held(&app, &SessionId::from("")).len();
            b.set(&app, &switch, true, own).unwrap();
            let after = b.grants().held(&app, &SessionId::from(""));
            assert_eq!(after.len(), before + 1, "{switch:?}: {after:?}");
            let want = &switch_grants(&app, &switch)[0];
            let got = after.iter().any(|h| {
                h.scope == want.scope && h.effect == want.effect && h.ask_first == want.ask_first
            });
            assert!(got, "{switch:?}: {after:?}");
        }
    });
    t.case(CASES[1], || {
        let b = make();
        let refused = b.set(&app, &Switch::Control, true, own).unwrap_err();
        assert!(refused.contains("screen"), "{refused}");
        assert!(held_on(b.grants(), &app, ScopeKind::App).is_empty());
        assert_ne!(b.grants().switch(&app, &Switch::Control), SwitchState::On);
    });
    t.case(CASES[2], || {
        let b = make();
        b.set(&app, &Switch::Screen, true, own).unwrap();
        b.set(&app, &Switch::Control, true, own).unwrap();
        b.set(&app, &Switch::Screen, false, own).unwrap();
        assert_eq!(b.grants().switch(&app, &Switch::Control), SwitchState::Off);
        assert!(held_on(b.grants(), &app, ScopeKind::App).is_empty());
        assert!(held_on(b.grants(), &app, ScopeKind::Screen).is_empty());
    });
    t.case(CASES[3], || {
        let b = make();
        for switch in ALL {
            let got = b.set(&app, &switch, true, AppKindHint::Other);
            assert_eq!(got.unwrap_err(), NOT_OWN, "{switch:?}");
        }
        assert!(b.grants().held(&app, &SessionId::from("")).is_empty());
    });
    let mic = switch_grants(&app, &Switch::Microphone).remove(0);
    step(&mut t, CASES[4], || {
        let b = make();
        b.set(&app, &Switch::Microphone, true, own).unwrap();
        b.remember(&s1, "transcribe", &mic.scope);
        b.set(&app, &Switch::Microphone, false, own).unwrap();
        let read = Effect::ReadsPrivateData;
        let off = b.grants().check(&app, &s1, &read, &mic.scope);
        assert!(matches!(off, GrantAnswer::Deny(_)), "{off:?}");
        b.set(&app, &Switch::Microphone, true, own).unwrap();
        assert_eq!(
            b.grants().switch(&app, &Switch::Microphone),
            SwitchState::On
        );
        // Back on: a fresh grant, with nothing remembered from before
        // (the microphone's grant does not ask, so remembered answers
        // are read on a folder grant in the revoking suite).
        assert_eq!(b.grants().held(&app, &s1).len(), 1);
    });
    t.case(CASES[5], || {
        let b = make();
        b.set(&app, &Switch::Screen, true, own).unwrap();
        b.set(&app, &Switch::Control, true, own).unwrap();
        let editor = scope(ScopeKind::App, "com.example.editor", "Editor");
        let act = Effect::ActsOutward;
        for session in [&s1, &SessionId::from("s2")] {
            assert_eq!(
                b.grants().check(&app, session, &act, &editor),
                GrantAnswer::Ask
            );
        }
        b.remember(&s1, "screen_act", &editor);
        assert_eq!(b.grants().check(&app, &s1, &act, &editor), GrantAnswer::Ask);
    });
    t.case(CASES[6], || {
        let b = make();
        for switch in ALL {
            assert_eq!(b.grants().switch(&app, &switch), SwitchState::NotAsked);
        }
        b.set(&app, &Switch::Typing, true, own).unwrap();
        b.set(&app, &Switch::Typing, false, own).unwrap();
        assert_eq!(b.grants().switch(&app, &Switch::Typing), SwitchState::Off);
        let other = AppId::from("notes");
        assert_eq!(
            b.grants().switch(&other, &Switch::Typing),
            SwitchState::NotAsked
        );
    });
    t
}

#[cfg(test)]
#[path = "switches_tests.rs"]
mod tests;
