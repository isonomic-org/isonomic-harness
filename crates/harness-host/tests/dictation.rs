// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Dictation in the host: who may start one and for how long a token is
//! good, a microphone that never starts, where the text is aimed, what a
//! subscriber's updates change, and a spoken message that types nothing.

#[path = "captures/bench.rs"]
mod bench;

use bench::*;
use harness_core::capture::*;
use harness_core::senses::errors;
use harness_host::*;
use harness_senses::{Listener, ScriptedListener, SpeechRole};

/// A dictation that said `text` and stopped.
fn dictate(b: &Bench, text: &str) -> CaptureId {
    let id = b.start().unwrap();
    b.hear(final_(0, 1_900, text));
    b.m.advance(2_000);
    b.stop(&id, false).unwrap();
    id
}

/// T-DIC-05-3
#[test]
fn capture_token_is_single_use_and_expires() {
    let b = bench();
    let token = b.token();
    b.m.advance(5_000);
    let id = b.start_with(token.clone()).unwrap();
    assert_eq!(id, CaptureId::from("cap_0001"));
    b.stop(&id, true).unwrap();
    assert_eq!(b.start_with(token), Err(HostError::MissingUserAction));
    b.m.advance(14_000);
    let late = b.token();
    b.m.advance(11_000);
    assert_eq!(b.start_with(late), Err(HostError::MissingUserAction));
    let starts = b.types().iter().filter(|t| **t == "capture.start").count();
    assert_eq!(starts, 1);
}

/// T-DIC-06-3
#[test]
fn no_frame_within_two_seconds_fails_the_capture() {
    let ear = ScriptedListener::default()
        .with_roles(vec![harness_senses::listener::RoleInfo::ready(
            SpeechRole::Accurate,
            false,
        )])
        .ready_after(60_000);
    let b = bench_with(ear, true, "dictation");
    let answer = b.starting();
    b.m.advance(2_000);
    b.m.advance(1_000);
    let end = &b.ends()[0];
    assert_eq!(end.reason, CaptureStop::Failed);
    assert_eq!(end.error.as_ref().unwrap().code, errors::SENSES_UNAVAILABLE);
    let got = answer.lock().unwrap().take().expect("an answer");
    assert_eq!(code(got), errors::SENSES_UNAVAILABLE);
    assert_eq!(b.ear.busy(), None);
    assert!(b.delivered().is_empty());
}

/// T-DIC-14-2
#[test]
fn target_start_uses_key_down_focus() {
    for (target, want) in [("start", "f1"), ("stop", "f2")] {
        let b = dictation_with(&format!("target = \"{target}\""));
        b.hand.set_focus(focus_in("com.example.mail", "f1", false));
        let id = b.start().unwrap();
        b.hear(final_(0, 900, "hello"));
        b.m.advance(1_000);
        b.hand.set_focus(focus_in("com.example.notes", "f2", false));
        b.stop(&id, false).unwrap();
        let done = &b.delivered()[0];
        // The fake types only into the focus it was given: f2 is in front.
        match want {
            "f2" => assert_eq!(done.outcome, DeliveryOutcome::Inserted, "{target}"),
            _ => {
                assert_eq!(done.outcome, DeliveryOutcome::Refused, "{target}");
                let why = &done.error.as_ref().unwrap().code;
                assert_eq!(why, errors::TYPING_MOVED);
            }
        }
        let app = done.app.as_ref().map(|a| a.id.as_str());
        let aimed = if want == "f1" {
            "com.example.mail"
        } else {
            "com.example.notes"
        };
        assert_eq!(app, Some(aimed), "{target}");
    }
}

/// T-DIC-08-2
#[test]
fn dropping_capture_deltas_changes_no_event() {
    let run = |subscribed: bool| {
        let b = bench();
        let sub = subscribed.then(|| b.m.block_on(b.m.host.subscribe(&b.app, &b.s, 0)).unwrap());
        dictate(&b, "we ship on friday");
        drop(sub);
        let log = b.m.log(&b.s);
        serde_json::to_string(&log).unwrap()
    };
    assert_eq!(run(true), run(false));
}

/// T-DIC-30-1
#[test]
fn voice_input_never_delivers() {
    let text = own_preset("chat-voice", "[\"voice_input\"]");
    let b = bench_on(listener(), true, "chat-voice", Some(&text));
    let spec = CaptureSpec {
        kind: CaptureKind::VoiceInput,
        ..dictation()
    };
    let token = b.token_for(&spec);
    let before = b.m.log(&b.s).len();
    let started = b.m.host.start_capture(&b.app, &b.s, spec, token);
    let id = b.m.block_on(started).unwrap();
    b.hear(final_(0, 900, "hello"));
    b.hear(final_(1_000, 1_500, "there"));
    b.m.advance(2_000);
    let stop = b.m.host.stop_capture(&b.app, &b.s, &id, stopped(false));
    b.m.block_on(stop).unwrap();
    assert_eq!(
        b.types(),
        [
            "capture.start",
            "transcript",
            "transcript",
            "transcript",
            "capture.end"
        ]
    );
    assert!(b.delivered().is_empty());
    assert!(b.hand.inserts().is_empty());
    // Nothing but the capture is written: no turn, no flag.
    let log = b.m.log(&b.s);
    let rest = log[before..].iter().map(|e| e.event.type_name());
    assert!(rest
        .clone()
        .all(|t| t.starts_with("capture.") || t == "transcript"));
    assert_eq!(rest.count(), 5);
    let fitted = b.m.host.capture_text(&b.app, &b.s, &id, Default::default());
    let text = b.m.block_on(fitted).unwrap();
    assert!(text.starts_with("Hello there"), "{text}");
}

/// A spoken message's text keeps the spec's terms.
#[test]
fn voice_input_text_keeps_the_spec_terms() {
    let text = own_preset("chat-voice", "[\"voice_input\"]");
    let b = bench_on(listener(), true, "chat-voice", Some(&text));
    let spec = CaptureSpec {
        kind: CaptureKind::VoiceInput,
        vocabulary: vec!["Ana".into()],
        ..dictation()
    };
    let token = b.token_for(&spec);
    let started = b.m.host.start_capture(&b.app, &b.s, spec, token);
    let id = b.m.block_on(started).unwrap();
    b.hear(final_(0, 900, "tell ana it is done"));
    b.m.advance(2_000);
    let stop = b.m.host.stop_capture(&b.app, &b.s, &id, stopped(false));
    b.m.block_on(stop).unwrap();
    let fitted = b.m.host.capture_text(&b.app, &b.s, &id, Default::default());
    let text = b.m.block_on(fitted).unwrap();
    assert!(text.starts_with("Tell Ana it is done"), "{text}");
}
