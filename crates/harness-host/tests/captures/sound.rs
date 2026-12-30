// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sound captures in the host: what the computer allows, the mark a person
//! sees, a meeting's pause and resume, and its transcript becoming a turn.

use crate::bench::*;
use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;
use harness_host::user_actions::Target;
use harness_host::*;
use harness_senses::capture::IndicatorKey;
use harness_senses::listener::{ListenerStatus, Permission, RoleInfo, Route};
use harness_senses::{EndReason, Heard, ScriptedListener, SenseError, SpeechRole};

fn status(system_audio: Option<SystemPath>, microphone: Permission) -> ListenerStatus {
    ListenerStatus {
        microphone,
        system_audio,
        system_permission: Permission::Granted,
        route: Route::Unknown,
        call_app: None,
    }
}

fn ear() -> ScriptedListener {
    ScriptedListener::default().with_roles(vec![
        RoleInfo::ready(SpeechRole::Fast, false),
        RoleInfo::ready(SpeechRole::Accurate, true),
    ])
}

fn meeting_bench(ear: ScriptedListener) -> Bench {
    bench_with(ear, true, "meeting")
}

// T-AUD-07-2
#[test]
fn system_source_on_unsupported_version_keeps_the_token() {
    let b = meeting_bench(ear().with_status(status(None, Permission::Granted)));
    b.grant(system(), Effect::ReadsPrivateData);
    let token = b.token_for(&meeting());
    let started =
        b.m.host
            .start_capture(&b.app, &b.s, meeting(), token.clone());
    assert_eq!(code(b.m.block_on(started)), errors::SENSES_UNSUPPORTED);
    assert!(b.types().is_empty());
    assert!(!b.ear.calls().contains(&"start"));
    // The token is still good for a microphone-only meeting check: it was
    // not used up.
    let scopes = &b.m.scopes;
    let target = Target::Capture {
        kind: CaptureKind::Meeting,
        sources: meeting().sources,
    };
    assert!(scopes.verify_action(&b.app, token.as_ref().unwrap(), &b.s, &target));
}

#[test]
fn a_refused_microphone_says_so() {
    let b = meeting_bench(ear().with_status(status(Some(SystemPath::Tap), Permission::Denied)));
    let e =
        b.m.block_on(b.m.host.start_capture(&b.app, &b.s, dictation(), b.token()));
    assert_eq!(code(e), errors::SENSES_NOT_PERMITTED);
    assert!(b.types().is_empty());
}

// T-AUD-37-1
#[test]
fn non_local_listener_is_refused() {
    let mut wide = RoleInfo::ready(SpeechRole::Wide, false);
    wide.local = false;
    let b = bench_with(
        ScriptedListener::default().with_roles(vec![wide]),
        true,
        "dictation",
    );
    assert_eq!(code(b.start()), errors::SENSES_UNSUPPORTED);
    assert!(b.types().is_empty());
}

// T-AUD-35-1
#[test]
fn capture_never_starts_without_a_gesture() {
    let b = meeting_bench(ear());
    b.grant(system(), Effect::ReadsPrivateData);
    let voice = CaptureSpec {
        kind: CaptureKind::VoiceInput,
        ..dictation()
    };
    for spec in [dictation(), voice, meeting()] {
        let started = b.m.host.start_capture(&b.app, &b.s, spec, None);
        assert!(matches!(
            b.m.block_on(started),
            Err(HostError::MissingUserAction)
        ));
    }
    assert!(b.types().is_empty());
    assert!(!b.ear.calls().contains(&"start"));
}

// T-AUD-06-3
#[test]
fn system_source_needs_matching_token() {
    let b = meeting_bench(ear());
    b.grant(system(), Effect::ReadsPrivateData);
    let mic_only = CaptureSpec {
        sources: vec![CaptureSource::Mic],
        ..meeting()
    };
    let token = b.token_for(&mic_only);
    let started = b.m.host.start_capture(&b.app, &b.s, meeting(), token);
    assert!(matches!(
        b.m.block_on(started),
        Err(HostError::MissingUserAction)
    ));
    assert!(b.types().is_empty());
    assert!(!b.ear.calls().contains(&"start"));
}

/// What ends a capture of the bench.
type Ender = dyn Fn(&Bench, &CaptureId);

// T-AUD-25-2
#[test]
fn indicator_is_set_and_cleared_for_every_end_reason() {
    let b = meeting_bench(ear());
    let ends: [(&str, Box<Ender>); 4] = [
        ("stopped", Box::new(|b, id| b.stop(id, false).unwrap())),
        ("cancelled", Box::new(|b, id| b.stop(id, true).unwrap())),
        (
            "failed",
            Box::new(|b, _| {
                let broke = SenseError::new(errors::SPEECH_FAILED, "Broke.");
                b.hear(Heard::Ended(EndReason::Failed(broke)));
            }),
        ),
        (
            "limit",
            Box::new(|b, _| {
                b.m.advance(harness_policy::capture::SPEECH_MAX_MS - 1);
                b.m.advance(1_000);
                b.m.run();
            }),
        ),
    ];
    for (n, (reason, end)) in ends.iter().enumerate() {
        let id = b.start().unwrap();
        end(&b, &id);
        b.m.run();
        let shown: Vec<_> = b.mark.calls().into_iter().filter(|c| c.1 == id).collect();
        assert_eq!(shown.len(), 2, "{reason}: {shown:?} {:?}", b.types());
        assert_eq!(shown[0].2, Some(IndicatorKey::Listening), "{reason}");
        assert_eq!(shown[1].2, None, "{reason}");
        assert_eq!(b.ends().len(), n + 1, "{reason}");
    }
    let id = b.start().unwrap();
    b.m.grants.revoke(&"voice".into(), &mic());
    b.m.advance(1_000);
    b.m.run();
    assert_eq!(b.ends().last().unwrap().reason, CaptureStop::Revoked);
    let last = b.mark.calls().into_iter().rfind(|c| c.1 == id);
    assert_eq!(last.map(|c| c.2), Some(None));
}

// T-AUD-25-3
#[test]
fn capture_without_indicator_is_ended() {
    let b = meeting_bench(ear());
    b.mark.fail_on(1);
    let first = b.start();
    assert_eq!(code(first), errors::SENSES_UNAVAILABLE);
    assert!(!b.ear.calls().contains(&"start"), "nothing listened unseen");
    let end = &b.ends()[0];
    assert_eq!(end.reason, CaptureStop::Failed);
    // The second run: the mark breaks at a pause of a running meeting.
    let b = meeting_bench(ear());
    b.mark.fail_on(2);
    let id = b.start_meeting().unwrap();
    let paused = b.m.host.pause_capture(&b.app, &b.s, &id, None);
    assert_eq!(b.m.block_on(paused).unwrap(), 0);
    b.m.run();
    let end = b.ends().pop().unwrap();
    assert_eq!(end.reason, CaptureStop::Failed);
    assert_eq!(end.error.unwrap().code, errors::SENSES_UNAVAILABLE);
    assert!(b.ear.calls().contains(&"cancel"));
}

// T-AUD-28-2
#[test]
fn resume_needs_a_fresh_capture_token() {
    let b = meeting_bench(ear());
    let id = b.start_meeting().unwrap();
    let paused = b.m.host.pause_capture(&b.app, &b.s, &id, None);
    b.m.block_on(paused).unwrap();
    let other = b.m.action_token(
        &b.app,
        &b.s,
        Target::Resume {
            capture: CaptureId::from("cap_0002"),
        },
    );
    let fresh = b.m.action_token(
        &b.app,
        &b.s,
        Target::Resume {
            capture: id.clone(),
        },
    );
    let resume =
        |t: Option<&UserActionToken>| b.m.block_on(b.m.host.resume_capture(&b.app, &b.s, &id, t));
    assert!(matches!(resume(None), Err(HostError::MissingUserAction)));
    assert!(matches!(
        resume(Some(&other)),
        Err(HostError::MissingUserAction)
    ));
    resume(Some(&fresh)).unwrap();
    let resumes = b.ear.calls().iter().filter(|c| **c == "resume").count();
    assert_eq!(resumes, 1);
    let open = b.m.host.list_captures(&b.app);
    assert_eq!(open[0].phase, CapturePhase::Listening);
}

// A resume the grants refuse leaves the person's token unspent.
#[test]
fn a_refused_resume_keeps_the_token() {
    use harness_host::ScopeResolver;
    let b = meeting_bench(ear());
    let id = b.start_meeting().unwrap();
    let paused = b.m.host.pause_capture(&b.app, &b.s, &id, None);
    b.m.block_on(paused).unwrap();
    let target = Target::Resume {
        capture: id.clone(),
    };
    let fresh = b.m.action_token(&b.app, &b.s, target.clone());
    b.m.grants.revoke(&"voice".into(), &system());
    let resume = b.m.host.resume_capture(&b.app, &b.s, &id, Some(&fresh));
    assert_eq!(code(b.m.block_on(resume)), errors::CAPTURE_NOT_GRANTED);
    assert!(
        b.m.scopes.verify_action(&b.app, &fresh, &b.s, &target),
        "unspent"
    );
}

#[test]
fn a_meeting_stopped_with_notes_becomes_one_turn() {
    let b = meeting_bench(ear());
    let id = b.start_meeting().unwrap();
    b.hear(final_(0, 2_000, "Shall we start?"));
    b.m.model.text("Noted.");
    let input = StopInput {
        notes: Some("Budget first.".into()),
        discard: false,
    };
    b.m.block_on(b.m.host.stop_capture(&b.app, &b.s, &id, input))
        .unwrap();
    b.m.run();
    let log = b.m.log(&b.s);
    let start = log.iter().find_map(|e| match &e.event {
        Event::TurnStart(t) => Some(t.clone()),
        _ => None,
    });
    assert_eq!(start.unwrap().cause, Cause::Capture);
    let again =
        b.m.host
            .finish_capture(&b.app, &b.s, &id, StopInput::default());
    b.m.model.text("Noted again.");
    let turn = b.m.block_on(again).unwrap();
    assert!(turn.is_some());
    let unknown =
        b.m.host
            .finish_capture(&b.app, &b.s, &"cap_0042".into(), StopInput::default());
    assert_eq!(code(b.m.block_on(unknown)), errors::CAPTURE_UNKNOWN);
}

// T-AUD-31-4: what is said aloud stops before anything listens.
#[test]
fn capture_start_stops_a_reading() {
    use harness_senses::speech::{SpeakSpec, Speaker, Spoken, SpokenEnd};
    let b = bench();
    let spec = SpeakSpec {
        session: b.s.clone(),
        utterance: "read-4-0".into(),
        text: "The plan has three parts.".into(),
        voice: None,
        rate: 100,
    };
    let mut sound = b.m.block_on(b.voice.speak(&spec)).unwrap();
    let mut items = || b.m.block_on(harness_core::future::next(&mut sound));
    assert_eq!(items(), Some(Spoken::Started));
    b.start().unwrap();
    let calls = b.voice.calls();
    assert!(calls.contains(&"stop"), "{calls:?}");
    assert_eq!(b.ear.specs().len(), 1, "the listener started after");
    let rest: Vec<Spoken> = std::iter::from_fn(&mut items).collect();
    assert_eq!(rest.last(), Some(&Spoken::Ended(SpokenEnd::Stopped)));
}
