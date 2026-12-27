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
    assert_eq!(longest(&CaptureKind::VoiceInput), 20 * 60_000);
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
