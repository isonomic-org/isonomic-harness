// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The capture decision from outside the crate: when several conditions
//! fail, the first in order is the one reported, and no refused request
//! reaches the person's token.

use harness_core::capture::{CaptureKind, CaptureSource};
use harness_core::{AppId, ScopeKind, SessionClass};
use harness_policy::capture::{judge, longest, CaptureRefusal, CaptureRequest};
use harness_policy::{AppKind, Caller};
use std::cell::Cell;

struct Ask {
    class: SessionClass,
    caller: Caller,
    allowed: Vec<CaptureKind>,
    granted: bool,
    busy: bool,
}

fn fails_all() -> Ask {
    Ask {
        class: SessionClass::Autonomous,
        caller: Caller::App {
            app: AppId::from("other"),
            kind: AppKind::ThirdParty,
        },
        allowed: vec![],
        granted: false,
        busy: true,
    }
}

fn judged(a: &Ask) -> (Result<(), CaptureRefusal>, bool) {
    let asked = Cell::new(false);
    let r = CaptureRequest {
        caller: &a.caller,
        owner: &AppId::from("voice"),
        class: &a.class,
        allowed: &a.allowed,
        kind: &CaptureKind::Dictation,
        sources: &[CaptureSource::Mic],
        delivers: true,
    };
    let verdict = judge(
        &r,
        |_, _| a.granted,
        a.busy,
        || {
            asked.set(true);
            true
        },
    );
    (verdict, asked.get())
}

// T-PRM-13-1
#[test]
fn the_first_failing_condition_is_the_one_reported() {
    let mut a = fails_all();
    let mut seen = vec![];
    seen.push(judged(&a));
    a.class = SessionClass::Interactive;
    seen.push(judged(&a));
    a.caller = Caller::first_party("voice");
    seen.push(judged(&a));
    a.allowed = vec![CaptureKind::Dictation];
    seen.push(judged(&a));
    a.granted = true;
    seen.push(judged(&a));
    a.busy = false;
    seen.push(judged(&a));
    let want = [
        Err(CaptureRefusal::Class),
        Err(CaptureRefusal::Caller),
        Err(CaptureRefusal::Preset),
        Err(CaptureRefusal::NotGranted(ScopeKind::Audio, "mic")),
        Err(CaptureRefusal::Busy),
        Ok(()),
    ];
    for (i, ((got, asked), want)) in seen.into_iter().zip(want).enumerate() {
        assert_eq!(got, want, "step {i}");
        assert_eq!(asked, want.is_ok(), "the token is asked only at the end");
    }
}

// T-PRM-13-2
#[test]
fn each_kind_has_its_ceiling() {
    assert_eq!(longest(&CaptureKind::Dictation), 20 * 60_000);
    // A spoken message is short (rule DIC-12.1).
    assert_eq!(longest(&CaptureKind::VoiceInput), 2 * 60_000);
    assert_eq!(longest(&CaptureKind::Meeting), 4 * 3_600_000);
    let codes: Vec<_> = [
        CaptureRefusal::Class,
        CaptureRefusal::Caller,
        CaptureRefusal::Preset,
        CaptureRefusal::NotGranted(ScopeKind::Audio, "mic"),
        CaptureRefusal::Busy,
        CaptureRefusal::NoToken,
    ]
    .iter()
    .map(CaptureRefusal::code)
    .collect();
    let want = [
        Some("capture.class"),
        Some("capture.caller"),
        Some("capture.preset"),
        Some("capture.not_granted"),
        Some("capture.busy"),
        None,
    ];
    assert_eq!(codes, want);
}

fn request<'a>(
    caller: &'a Caller,
    allowed: &'a [CaptureKind],
    kind: &'a CaptureKind,
    delivers: bool,
) -> CaptureRequest<'a> {
    CaptureRequest {
        caller,
        owner: &OWNER,
        class: &SessionClass::Interactive,
        allowed,
        kind,
        sources: &[CaptureSource::Mic],
        delivers,
    }
}

static OWNER: std::sync::LazyLock<AppId> = std::sync::LazyLock::new(|| AppId::from("voice"));

/// T-DIC-05-1: each condition flipped alone refuses with its own reason.
#[test]
fn capture_judge_refuses_each_missing_condition() {
    let voice = Caller::first_party("voice");
    let dictation = CaptureKind::Dictation;
    let allowed = [CaptureKind::Dictation];
    let fine = request(&voice, &allowed, &dictation, true);
    let run = |r: &CaptureRequest<'_>, mic: bool, typing: bool, busy: bool, token: bool| {
        let grant = |k: &ScopeKind, _: &str| match k {
            ScopeKind::Typing => typing,
            _ => mic,
        };
        judge(r, grant, busy, || token)
    };
    assert_eq!(run(&fine, true, true, false, true), Ok(()));
    let autonomous = CaptureRequest {
        class: &SessionClass::Autonomous,
        ..fine
    };
    assert_eq!(
        run(&autonomous, true, true, false, true),
        Err(CaptureRefusal::Class)
    );
    let other = Caller::first_party("other");
    let r = request(&other, &allowed, &dictation, true);
    assert_eq!(
        run(&r, true, true, false, true),
        Err(CaptureRefusal::Caller)
    );
    let r = request(&voice, &[], &dictation, true);
    assert_eq!(
        run(&r, true, true, false, true),
        Err(CaptureRefusal::Preset)
    );
    assert_eq!(
        run(&fine, true, true, false, false),
        Err(CaptureRefusal::NoToken)
    );
    assert_eq!(
        run(&fine, true, true, true, true),
        Err(CaptureRefusal::Busy)
    );
    let mic = CaptureRefusal::NotGranted(ScopeKind::Audio, "mic");
    assert_eq!(run(&fine, false, true, false, true), Err(mic));
    let typing = CaptureRefusal::NotGranted(ScopeKind::Typing, "cursor");
    assert_eq!(run(&fine, true, false, false, true), Err(typing));
    // A dictation that puts its text on the clipboard needs no typing.
    let copy = request(&voice, &allowed, &dictation, false);
    assert_eq!(run(&copy, true, false, false, true), Ok(()));
}

/// T-DIC-30-3
#[test]
fn voice_input_needs_preset_and_token() {
    let voice = Caller::first_party("voice");
    let kind = CaptureKind::VoiceInput;
    let none = request(&voice, &[], &kind, false);
    let refused = judge(&none, |_, _| true, false, || true).unwrap_err();
    assert_eq!(refused, CaptureRefusal::Preset);
    assert_eq!(refused.code(), Some("capture.preset"));
    let allowed = [CaptureKind::VoiceInput];
    let no_token = request(&voice, &allowed, &kind, false);
    let refused = judge(&no_token, |_, _| true, false, || false).unwrap_err();
    assert_eq!(refused, CaptureRefusal::NoToken);
    assert_eq!(
        refused.code(),
        None,
        "the host answers it as a missing user action"
    );
    let typing_only = |k: &ScopeKind, _: &str| *k != ScopeKind::Typing;
    assert_eq!(judge(&no_token, typing_only, false, || true), Ok(()));
}

/// T-DIC-39-1
#[test]
fn only_owner_app_or_shell_may_start() {
    let dictation = CaptureKind::Dictation;
    let allowed = [CaptureKind::Dictation];
    for caller in [
        Caller::App {
            app: AppId::from("voice"),
            kind: AppKind::View,
        },
        Caller::App {
            app: AppId::from("voice"),
            kind: AppKind::ThirdParty,
        },
        Caller::first_party("other"),
    ] {
        let r = request(&caller, &allowed, &dictation, true);
        let verdict = judge(&r, |_, _| true, false, || true);
        assert_eq!(verdict, Err(CaptureRefusal::Caller), "{caller:?}");
    }
    let r = request(&Caller::Shell, &allowed, &dictation, true);
    assert_eq!(judge(&r, |_, _| true, false, || true), Ok(()));
}

#[test]
fn spoken_messages_and_dictations_have_their_ceilings() {
    use harness_policy::capture::default_ms;
    assert_eq!(longest(&CaptureKind::Dictation), 1_200_000);
    assert_eq!(default_ms(&CaptureKind::Dictation), 300_000);
    assert_eq!(longest(&CaptureKind::VoiceInput), 120_000);
    assert_eq!(default_ms(&CaptureKind::VoiceInput), 120_000);
}
