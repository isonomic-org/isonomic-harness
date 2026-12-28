// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen in policy: a turn with a screen part sets both flags, a
//! screen watch needs the person's act and the screen grant, pointing is
//! always allowed, and an unknown kind is never started.

use harness_core::access::{Access, GrantAnswer, Scope};
use harness_core::capture::{CaptureKind, CaptureSource};
use harness_core::kits::kit_spec;
use harness_core::screen::{has_screen_text, ScreenNote};
use harness_core::*;
use harness_policy::capture::{judge, longest, CaptureRefusal, CaptureRequest};
use harness_policy::*;
use std::cell::Cell;

fn spec(name: &str, effects: &[Effect]) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: String::new(),
        input_schema: Value::Object(Default::default()),
        kind: ToolKind::Engine,
        effects: effects.to_vec(),
        concurrency: Concurrency::Parallel,
        scope: None,
    }
}

fn screen_turn() -> SessionEvent {
    let note = ScreenNote {
        app: "Mail".into(),
        window: "Inbox".into(),
        ..ScreenNote::default()
    };
    SessionEvent {
        session: SessionId::new("ses_1"),
        seq: 1,
        at: 0,
        turn: None,
        step: None,
        event: Event::System(System {
            origin: SystemOrigin::Context,
            text: "On the person's screen now".into(),
            context: Some(RequestContext {
                screen: Some(Box::new(note)),
                ..Default::default()
            }),
            memory: Vec::new(),
            memory_policy: None,
            memory_layout: None,
            untrusted: false,
        }),
    }
}

// T-LIV-04-2
#[test]
fn outward_action_asks_after_a_screen_turn() {
    let p = Policy {
        autonomy: Autonomy::Trusted,
        allow_outward: vec!["send".into()],
        undeclared_client_effects: false,
    };
    let send = spec("send", &[Effect::ActsOutward]);
    let mut f = Flags::default();
    assert_eq!(p.evaluate(&send, &f), Verdict::Allow);
    let live = [screen_turn()];
    assert!(has_screen_text(&live));
    // A screen part is private and untrusted at once.
    f.note(&[Effect::ReadsPrivateData, Effect::IngestsUntrustedContent]);
    assert_eq!(p.evaluate(&send, &f), Verdict::Ask(ApprovalRule::ThreeFlag));
}

fn watch(token: bool, granted: bool, kind: CaptureKind) -> (Result<(), CaptureRefusal>, bool) {
    let asked = Cell::new(false);
    let r = CaptureRequest {
        caller: &Caller::first_party("desk"),
        owner: &AppId::from("desk"),
        class: &SessionClass::Interactive,
        allowed: &[CaptureKind::ScreenWatch, kind.clone()],
        kind: &kind,
        sources: &[CaptureSource::Screen],
        delivers: false,
    };
    let seen = Cell::new(None);
    let v = judge(
        &r,
        |k, id| {
            seen.set(Some((k.clone(), id.to_owned())));
            granted
        },
        false,
        || {
            asked.set(true);
            token
        },
    );
    if v.is_ok() {
        assert_eq!(seen.take(), Some((ScopeKind::Screen, "apps".to_owned())));
    }
    (v, asked.get())
}

// T-LIV-11-1
#[test]
fn judge_refuses_a_screen_watch_without_its_token() {
    let k = CaptureKind::ScreenWatch;
    assert_eq!(
        watch(false, true, k.clone()).0,
        Err(CaptureRefusal::NoToken)
    );
    let denied = watch(true, false, k.clone());
    assert_eq!(
        denied,
        (
            Err(CaptureRefusal::NotGranted(ScopeKind::Screen, "apps")),
            false
        )
    );
    assert_eq!(
        CaptureRefusal::NotGranted(ScopeKind::Screen, "apps").message(),
        "The app has no permission to read the screen."
    );
    assert_eq!(watch(true, true, k.clone()), (Ok(()), true));
    assert_eq!(longest(&k), 43_200_000);
}

#[test]
fn a_screen_watch_watches_the_screen_alone() {
    for sources in [
        vec![],
        vec![CaptureSource::Mic],
        vec![CaptureSource::Screen, CaptureSource::Mic],
    ] {
        let r = CaptureRequest {
            caller: &Caller::Shell,
            owner: &AppId::from("desk"),
            class: &SessionClass::Interactive,
            allowed: &[CaptureKind::ScreenWatch],
            kind: &CaptureKind::ScreenWatch,
            sources: &sources,
            delivers: false,
        };
        let v = judge(&r, |_, _| true, false, || true);
        assert_eq!(v, Err(CaptureRefusal::Preset), "{sources:?}");
    }
}

// T-LIV-19-4
#[test]
fn screen_point_is_allowed_in_every_flag_state() {
    let spec = kit_spec("screen_point").unwrap().tool_spec();
    assert!(spec.effects.is_empty());
    let a = Access {
        sensitive: false,
        scope: Scope {
            kind: ScopeKind::Screen,
            id: "apps".into(),
            label: "apps".into(),
        },
        preview: Vec::new(),
        reversible: true,
        remember: Remember::Once,
        confined: false,
        effects: None,
        also: Vec::new(),
        adds: Vec::new(),
    };
    let mut cases = 0;
    for level in [Autonomy::Strict, Autonomy::Supervised, Autonomy::Trusted] {
        for (private, untrusted) in [(false, false), (true, false), (false, true), (true, true)] {
            let p = Policy {
                autonomy: level,
                ..Policy::default()
            };
            let mut f = Flags { private, untrusted };
            let before = f;
            let grant = GrantAnswer::Allow;
            let v = p.judge(
                &spec,
                &f,
                Some(Resolved {
                    access: &a,
                    grant: &grant,
                }),
            );
            assert_eq!(v, Verdict::Allow, "{level:?} {f:?}");
            f.note(&spec.effects);
            assert_eq!(f, before);
            cases += 1;
        }
    }
    assert_eq!(cases, 12);
}

// T-LIV-29-1
#[test]
fn unknown_capture_kind_is_refused() {
    let (v, asked) = watch(true, true, CaptureKind::Other("screen_record".into()));
    assert_eq!(v, Err(CaptureRefusal::Preset));
    assert!(!asked);
}
