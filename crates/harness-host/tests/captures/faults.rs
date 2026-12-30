// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Captures when the parts around the host are slow, silent or broken: a
//! capture always ends, the log always says how, and the next can start.

use crate::bench::*;
use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;
use harness_host::*;
use harness_senses::{Listener, SpeechRole};
use std::sync::atomic::Ordering::SeqCst;
use std::task::{Context, Waker};

fn answered(a: &Started) -> String {
    code(a.lock().unwrap().take().expect("an answer"))
}

/// A dictation that said one thing.
fn dictating(b: &Bench) -> CaptureId {
    let id = b.start().unwrap();
    b.hear(final_(0, 1_900, "the plan"));
    b.m.advance(2_000);
    id
}

#[test]
fn what_ends_a_capture_never_cuts_its_own_writing_short() {
    for discard in [true, false] {
        let b = bench();
        let id = b.start().unwrap();
        b.m.advance(1_000);
        // The words are on their way to the disk as the end comes.
        b.faults.append.shut();
        b.hear(final_(0, 900, "on its way"));
        match discard {
            true => b.stop(&id, true).unwrap(),
            false => {
                b.m.grants.revoke(&"voice".into(), &mic());
                b.m.advance(1_000);
            }
        }
        b.faults.append.open();
        b.m.run();
        assert_eq!(b.types(), ["capture.start", "transcript", "capture.end"]);
        let seqs: Vec<Seq> = b.m.log(&b.s).iter().map(|e| e.seq).collect();
        assert!(seqs.windows(2).all(|w| w[1] == w[0] + 1), "{seqs:?}");
        b.grant(mic(), Effect::ReadsPrivateData);
        b.free();
    }
}

#[test]
fn nothing_listens_before_the_log_says_so() {
    let b = bench();
    b.faults.append.shut();
    // The start's own write waits behind another one.
    let (host, app, s) = (b.m.host.clone(), b.app.clone(), b.s.clone());
    b.m.spawner.spawn(Box::pin(async move {
        let _ = host.rename_session(&app, &s, "Notes".into()).await;
    }));
    b.m.run();
    let answer = b.starting();
    assert!(b.ear.specs().is_empty() && b.types().is_empty());
    assert!(answer.lock().unwrap().is_none());
    b.faults.append.open();
    b.m.run();
    assert!(matches!(*answer.lock().unwrap(), Some(Ok(_))));
    assert_eq!(b.types(), ["capture.start"]);
    assert_eq!(b.ear.specs().len(), 1);
}

#[test]
fn a_start_that_cannot_be_saved_listens_to_nothing() {
    let b = bench();
    b.faults.append_fails.store(true, SeqCst);
    let answer = b.starting();
    b.m.advance(10_000);
    assert_eq!(answered(&answer), errors::CAPTURE_INTERRUPTED);
    assert!(b.ear.specs().is_empty());
    assert_eq!((b.ear.busy(), b.open()), (None, 0));
    // Another session has the microphone at once.
    b.faults.append_fails.store(false, SeqCst);
    let made =
        b.m.host
            .create_session(&b.app, &"dictation".into(), Default::default());
    let s = b.m.block_on(made).unwrap();
    let b = Bench { s, ..b };
    b.free();
}

#[test]
fn a_disk_that_fails_lets_go_of_the_microphone() {
    let b = bench();
    b.start().unwrap();
    b.faults.append_fails.store(true, SeqCst);
    b.hear(final_(0, 900, "lost"));
    b.m.advance(10_000);
    assert_eq!((b.ear.busy(), b.open()), (None, 0));
}

#[test]
fn a_stop_while_the_listener_begins_is_heard() {
    let b = bench();
    b.faults.start.shut();
    let answer = b.starting();
    let id = b.m.host.list_captures(&b.app)[0].capture.clone();
    b.m.advance(1_000);
    b.stop(&id, false).unwrap();
    assert!(b.ends().is_empty());
    b.faults.start.open();
    b.m.run();
    assert_eq!(answered(&answer), format!("{:?}", Ok::<_, HostError>(id)));
    assert_eq!(b.ends()[0].reason, CaptureStop::Stopped);
    b.free();
    // Thrown away, it need not begin at all.
    let b = bench();
    b.faults.start.shut();
    let answer = b.starting();
    let id = b.m.host.list_captures(&b.app)[0].capture.clone();
    b.stop(&id, true).unwrap();
    assert_eq!(answered(&answer), errors::CAPTURE_INTERRUPTED);
    b.faults.start.open();
    b.m.run();
    assert!(b.ear.specs().is_empty());
    b.free();
}

#[test]
fn a_stop_that_breaks_as_the_listener_begins_is_survived() {
    let b = bench();
    b.faults.start.shut();
    let answer = b.starting();
    let id = b.m.host.list_captures(&b.app)[0].capture.clone();
    b.m.advance(1_000);
    b.faults.stop_panics.store(true, SeqCst);
    b.stop(&id, false).unwrap();
    b.faults.start.open();
    b.m.run();
    assert!(matches!(*answer.lock().unwrap(), Some(Ok(_))));
    // What it says is still read.
    b.hear(final_(0, 900, "still here"));
    assert_eq!(b.types(), ["capture.start", "transcript"]);
    b.m.advance(121_000);
    assert_eq!(b.ends()[0].reason, CaptureStop::Failed);
    b.faults.stop_panics.store(false, SeqCst);
    b.free();
}

#[test]
fn a_listener_that_never_begins_is_given_up() {
    // A dictation whose microphone sends nothing in two seconds fails.
    let b = bench();
    b.faults.start.shut();
    let answer = b.starting();
    b.m.advance(1_999);
    assert!(answer.lock().unwrap().is_none());
    // At the watchdog's next look.
    b.m.advance(1_000);
    assert_eq!(answered(&answer), errors::SENSES_UNAVAILABLE);
    let end = &b.ends()[0];
    assert_eq!(end.reason, CaptureStop::Failed);
    assert_eq!(end.error.as_ref().unwrap().code, errors::SENSES_UNAVAILABLE);
    assert!(b.delivered().is_empty());
    b.faults.start.open();
    b.free();
}

#[test]
fn a_listener_that_breaks_ends_the_capture() {
    let b = bench();
    b.faults.start_panics.store(true, SeqCst);
    assert_eq!(code(b.start()), errors::SENSES_UNAVAILABLE);
    b.faults.start_panics.store(false, SeqCst);
    b.faults.stream_panics.store(true, SeqCst);
    b.start().unwrap();
    b.faults.stream_panics.store(false, SeqCst);
    let ends = b.ends();
    assert_eq!(ends.len(), 2);
    assert!(ends.iter().all(|e| e.reason == CaptureStop::Failed));
    b.free();
}

#[test]
fn a_stop_that_is_not_heard_does_not_hold_the_microphone() {
    for breaks in [true, false] {
        let b = bench();
        let id = dictating(&b);
        let fault = match breaks {
            true => &b.faults.stop_panics,
            false => &b.faults.deaf,
        };
        fault.store(true, SeqCst);
        b.stop(&id, false).unwrap();
        // It still hears, and that does not keep it.
        for _ in 0..119 {
            b.m.advance(1_000);
            let source = harness_senses::transcript::Source::Mic;
            b.hear(harness_senses::Heard::Level { source, level: 3 });
        }
        assert!(b.ends().is_empty());
        b.m.advance(2_000);
        let end = &b.ends()[0];
        assert_eq!(end.reason, CaptureStop::Failed);
        assert_eq!(end.error.as_ref().unwrap().code, errors::SPEECH_FAILED);
        assert!(b.delivered().is_empty());
        fault.store(false, SeqCst);
        b.free();
    }
}

#[test]
fn a_keyboard_nobody_answers_for_waits_two_seconds_at_most() {
    // A focus that breaks or never answers at the start does not stop
    // the dictation: where the text goes is read again at the stop.
    let b = bench();
    b.faults.focus_panics.store(true, SeqCst);
    let id = b.start().unwrap();
    b.faults.focus_panics.store(false, SeqCst);
    b.stop(&id, true).unwrap();
    b.faults.focus.shut();
    let answer = b.starting();
    b.m.advance(1_999);
    assert!(answer.lock().unwrap().is_none());
    assert_eq!(b.types(), ["capture.start", "capture.end"]);
    b.m.advance(1);
    assert!(matches!(*answer.lock().unwrap(), Some(Ok(_))));
    b.faults.focus.open();
}

#[test]
fn a_start_that_waits_does_not_outlive_its_session() {
    for archive in [true, false] {
        let b = bench();
        b.faults.focus.shut();
        let answer = b.starting();
        match archive {
            true => {
                let archived = b.m.host.archive_session(&b.app, &b.s, true);
                b.m.block_on(archived).unwrap();
            }
            false => b.m.block_on(b.m.host.shutdown()),
        }
        b.faults.focus.open();
        b.m.run();
        assert_eq!(answered(&answer), errors::CAPTURE_INTERRUPTED);
        assert!(b.types().is_empty() && b.ear.specs().is_empty());
        assert_eq!((b.ear.busy(), b.open()), (None, 0));
    }
}

#[test]
fn a_caller_that_goes_away_leaves_a_capture_that_can_be_stopped() {
    let b = bench();
    b.faults.start.shut();
    let mut start = b.m.host.start_capture(&b.app, &b.s, dictation(), b.token());
    let mut cx = Context::from_waker(Waker::noop());
    while b.open() == 0 {
        assert!(start.as_mut().poll(&mut cx).is_pending());
        b.m.run();
    }
    drop(start);
    b.faults.start.open();
    b.m.run();
    assert_eq!(b.ear.specs().len(), 1);
    let id = b.m.host.list_captures(&b.app)[0].capture.clone();
    b.stop(&id, true).unwrap();
    b.free();
}

#[test]
fn escape_counts_until_the_text_is_typed() {
    let b = bench();
    let id = dictating(&b);
    b.faults.focus.shut();
    b.stop(&id, false).unwrap();
    assert_eq!(b.ends()[0].reason, CaptureStop::Stopped);
    b.stop(&id, true).unwrap();
    b.faults.focus.open();
    b.m.run();
    assert_eq!(b.typed(), "");
    let done = b.delivered();
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].outcome, DeliveryOutcome::Cancelled);
    assert_eq!(
        (done[0].chars, done[0].text.as_deref()),
        (Some(0), Some(""))
    );
    // Too late: it is being typed.
    let id = dictating(&b);
    b.faults.insert.shut();
    b.stop(&id, false).unwrap();
    // The cancel is ignored.
    b.stop(&id, true).unwrap();
    b.faults.insert.open();
    b.m.run();
    assert_eq!(b.delivered()[1].outcome, DeliveryOutcome::Inserted);
}

#[test]
fn a_permission_withdrawn_after_the_stop_types_nothing() {
    for gone in [mic(), cursor()] {
        let b = bench();
        let id = dictating(&b);
        b.faults.focus.shut();
        b.stop(&id, false).unwrap();
        b.m.grants.revoke(&"voice".into(), &gone);
        b.faults.focus.open();
        b.m.run();
        let done = &b.delivered()[0];
        assert_eq!(done.outcome, DeliveryOutcome::Refused, "{gone:?}");
        let why = &done.error.as_ref().unwrap().code;
        assert_eq!(why, errors::CAPTURE_NOT_GRANTED);
        assert_eq!(b.typed(), "");
    }
}

#[test]
fn typing_that_breaks_may_have_left_something() {
    let b = bench();
    let id = dictating(&b);
    b.faults.insert_panics.store(true, SeqCst);
    b.stop(&id, false).unwrap();
    let done = &b.delivered()[0];
    assert_eq!(done.outcome, DeliveryOutcome::Refused);
    let why = &done.error.as_ref().unwrap().code;
    assert_eq!(why, errors::TYPING_UNFINISHED);
    b.free();
}

#[test]
fn a_session_that_fails_first_types_nothing() {
    let b = bench();
    let id = dictating(&b);
    b.faults.focus.shut();
    b.stop(&id, false).unwrap();
    b.m.inject_panic(&b.s);
    let input = Input {
        content: vec![Block::text("hello")],
        ..Default::default()
    };
    let _ = b.m.block_on(b.m.host.send(&b.app, &b.s, input));
    b.faults.focus.open();
    b.m.run();
    assert_eq!(b.typed(), "");
    assert_eq!(b.delivered().len(), 1);
    assert_eq!(b.open(), 0);
}

#[test]
fn a_microphone_someone_else_has_is_busy() {
    let b = bench();
    let spec = harness_senses::ListenSpec {
        session: "elsewhere".into(),
        capture: "cap_1".into(),
        sources: vec![harness_senses::transcript::Source::Mic],
        role: SpeechRole::Accurate,
        language: None,
        vocabulary: Vec::new(),
        partials: false,
        echo_cancel: EchoCancel::Off,
        kind: CaptureKind::Dictation,
        device: None,
        start_percent: 50,
        end_percent: 35,
        tail_ms: (200, 600),
        scope: harness_senses::listener::SystemScope::All,
    };
    let Ok(theirs) = b.m.block_on(b.ear.start(spec)) else {
        panic!("the microphone is free");
    };
    assert_eq!(code(b.start()), errors::CAPTURE_BUSY);
    assert!(b.types().is_empty());
    drop(theirs);
    // Ours, while it only begins to listen.
    b.faults.start.shut();
    b.starting();
    assert_eq!(b.ear.busy(), None);
    assert_eq!(code(b.start()), errors::CAPTURE_BUSY);
}
