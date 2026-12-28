// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Captures in the loop: their states, what the log says of each end, and
//! that a turn and a capture never touch each other. A dictation's finish
//! has its own tests (`dictation.rs`, `dictation_polish.rs`).

mod common;
use common::captures::*;
use common::*;
use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;
use harness_loop::*;
use harness_senses::transcript::Source;
use harness_senses::{EndReason, Heard, SenseError};

fn driver() -> Driver {
    Driver::new(Vec::new())
}

#[test]
fn a_listener_that_never_finishes_is_cut_off() {
    let (min, max) = (*DRAIN_WAIT_MS.start(), *DRAIN_WAIT_MS.end());
    for (listened, wait) in [(3_000, min), (300_000, 300_000), (4_000_000, max)] {
        let mut d = driver();
        let id = start_for(&mut d, CaptureKind::Dictation, 5_000_000);
        // An input takes a tenth of a second.
        d.advance(listened - 100);
        stop(&mut d, &id, false);
        let stopped = d.now;
        // It goes on hearing: the stop never reached it.
        let source = Source::Mic;
        d.advance(wait - 1_000);
        heard(&mut d, &id, Heard::Level { source, level: 9 });
        said(&mut d, &id, (listened, listened + 900), "still here");
        d.tick_at(stopped + wait - 1);
        assert!(ends(d.s.events()).is_empty(), "{listened}");
        assert_eq!(stops(&d.tick_at(stopped + wait)), [(true, false)]);
        let end = &ends(d.s.events())[0];
        assert_eq!(end.reason, CaptureStop::Failed);
        assert_eq!(end.error.as_ref().unwrap().code, errors::SPEECH_FAILED);
        assert!(deliveries(d.s.events()).is_empty());
        assert!(d.s.captures().is_empty());
    }
}

#[test]
fn a_withdrawn_permission_and_a_broken_listener_type_nothing() {
    let mut d = driver();
    let id = start(&mut d, CaptureKind::Dictation);
    said(&mut d, &id, (0, 2_000), "it works");
    let gone = CaptureInput::Revoked { capture: id };
    assert_eq!(stops(&capture(&mut d, gone)), [(true, false)]);
    let id = start(&mut d, CaptureKind::Dictation);
    said(&mut d, &id, (0, 2_000), "it works");
    let broke = SenseError::new(errors::SPEECH_FAILED, "It broke.");
    ended(&mut d, &id, EndReason::Failed(broke));
    let all = ends(d.s.events());
    assert_eq!(all[0].reason, CaptureStop::Revoked);
    assert_eq!(all[1].reason, CaptureStop::Failed);
    assert_eq!(all[1].error.as_ref().unwrap().code, errors::SPEECH_FAILED);
    assert!(deliveries(d.s.events()).is_empty());
}

#[test]
fn levels_and_partials_are_live_only_and_losses_are_counted() {
    let mut d = driver();
    let id = start(&mut d, CaptureKind::Dictation);
    let before = d.s.events().len();
    let source = Source::Mic;
    let outs = heard(&mut d, &id, Heard::Level { source, level: 200 });
    let [Output::Capture(delta)] = &outs[..] else {
        panic!("{outs:?}")
    };
    assert_eq!(delta.level, Some(100));
    let text = "it wor".to_string();
    let outs = heard(&mut d, &id, Heard::Partial { source, text });
    let [Output::Capture(delta)] = &outs[..] else {
        panic!("{outs:?}")
    };
    assert_eq!(delta.partial.as_deref(), Some("it wor"));
    heard(
        &mut d,
        &id,
        Heard::Lost {
            source,
            at_ms: 1_000,
            ms: 40,
        },
    );
    heard(
        &mut d,
        &id,
        Heard::Lost {
            source,
            at_ms: 2_000,
            ms: 60,
        },
    );
    assert_eq!(d.s.events().len(), before);
    said(&mut d, &id, (0, 300), "Thank you.");
    d.advance(1_000);
    stop(&mut d, &id, false);
    ended(&mut d, &id, EndReason::Stopped);
    let end = &ends(d.s.events())[0];
    assert_eq!(end.lost_ms, Some(100));
    assert_eq!(end.dropped.unwrap().stock, 1);
}

#[test]
fn a_capture_inside_a_turn_belongs_to_no_turn() {
    let mut d = driver();
    d.user("hello");
    let (id, outs) = dictated(&mut d, "beside the reply");
    assert_eq!(handed(&outs).len(), 1);
    d.send(Input::Cancel);
    assert_eq!(d.s.captures().len(), 1, "a turn's stop ends no capture");
    assert_eq!(d.s.captures()[0].capture, id);
    for e in d.s.events() {
        let name = e.event.type_name();
        if name.starts_with("capture.") || name == "transcript" {
            assert_eq!((&e.turn, &e.step), (&None, &None), "{name}");
        }
    }
    d.user("hello again");
    let next = &d.requests.last().unwrap().1;
    assert!(!format!("{next:?}").contains("beside the reply"));
}

#[test]
fn a_failed_or_closed_session_leaves_no_capture_open() {
    for fault in [true, false] {
        let mut d = driver();
        let (handed_over, _) = dictated(&mut d, "being typed");
        let waiting = start(&mut d, CaptureKind::Dictation);
        ready(&mut d, &waiting, 80);
        said(&mut d, &waiting, (200, 2_000), "not handed over");
        d.advance(3_000);
        stop(&mut d, &waiting, false);
        ended(&mut d, &waiting, EndReason::Stopped);
        start(&mut d, CaptureKind::Dictation);
        let outs = match fault {
            true => d.send(Input::Fail(ErrorInfo::new("loop.hang", "It hung."))),
            false => capture(&mut d, CaptureInput::Interrupt),
        };
        assert_eq!(stops(&outs), [(true, false)]);
        assert!(d.s.captures().is_empty());
        let done = deliveries(d.s.events());
        let got: Vec<_> = done
            .iter()
            .map(|d| (d.capture.clone(), d.outcome.clone()))
            .collect();
        assert_eq!(
            got,
            [
                (handed_over, DeliveryOutcome::Refused),
                (waiting, DeliveryOutcome::Kept)
            ]
        );
        assert_eq!(done[1].text.as_deref(), Some("Not handed over."));
        assert_eq!(ends(d.s.events())[2].reason, CaptureStop::Failed);
    }
}

fn reload(d: &Driver, events: Vec<SessionEvent>) -> Session {
    let cfg = Config::new(preset("test"), None, Vec::new());
    Session::resume(cfg, d.s.id().clone(), events, d.now + 1_000).0
}

/// T-DIC-19 rule 8: a dictation that ended and was never delivered is
/// kept with the rules' text when the session is next read.
#[test]
fn a_restart_completes_the_log_of_every_capture_once() {
    let mut d = driver();
    let waiting = start(&mut d, CaptureKind::Dictation);
    ready(&mut d, &waiting, 80);
    said(&mut d, &waiting, (200, 2_000), "being typed");
    d.advance(3_000);
    stop(&mut d, &waiting, false);
    ended(&mut d, &waiting, EndReason::Stopped);
    let open = start(&mut d, CaptureKind::Dictation);
    said(&mut d, &open, (100, 2_100), "still speaking");
    let again = reload(&d, d.s.events().to_vec());
    let end = ends(again.events()).pop().unwrap();
    assert_eq!(
        (&end.capture, end.duration_ms, end.segments),
        (&open, 2_100, 1)
    );
    let code = |e: &Option<ErrorInfo>| e.as_ref().unwrap().code.clone();
    assert_eq!(code(&end.error), errors::CAPTURE_INTERRUPTED);
    let done = deliveries(again.events());
    assert_eq!(done.len(), 1);
    assert_eq!(
        (&done[0].capture, &done[0].outcome),
        (&waiting, &DeliveryOutcome::Kept)
    );
    assert_eq!(done[0].text.as_deref(), Some("Being typed."));
    assert_eq!(code(&done[0].error), errors::CAPTURE_INTERRUPTED);
    // A second load has nothing left to write.
    let twice = reload(&d, again.events().to_vec());
    assert_eq!(twice.events().len(), again.events().len());
}

#[test]
fn a_restarted_session_gives_no_capture_id_twice() {
    let mut d = driver();
    let first = start(&mut d, CaptureKind::Dictation);
    d.s = reload(&d, d.s.events().to_vec());
    assert_ne!(start(&mut d, CaptureKind::Dictation), first);
}

#[test]
fn a_fork_leaves_the_parents_open_capture_alone() {
    let mut d = driver();
    start(&mut d, CaptureKind::Dictation);
    let parent = d.s.events().to_vec();
    let Some(Event::SessionStart(begin)) = parent.first().map(|e| e.event.clone()) else {
        panic!("a session.start")
    };
    let forked = Forked {
        from: d.s.id().clone(),
        at_seq: parent.last().unwrap().seq,
        after_turn: None,
        reason: ForkReason::Branch,
    };
    let cfg = Config::new(preset("test"), None, Vec::new());
    let id = SessionId::from("ses_0002");
    let (child, _) = Session::fork(cfg.clone(), id.clone(), begin, &parent, forked, d.now);
    let (again, _) = Session::resume(cfg, id, child.events().to_vec(), d.now);
    assert!(ends(again.events()).is_empty());
}
