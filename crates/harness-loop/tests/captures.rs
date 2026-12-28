// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Captures in the loop: their states, what the log says of each end, and
//! that a turn and a capture never touch each other.

mod common;
use common::*;
use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;
use harness_loop::*;
use harness_senses::dictate::Style;
use harness_senses::transcript::{HeardSegment, Source};
use harness_senses::{EndReason, Focus, Heard, Inserted, SenseError, SpeechRole};

fn capture(d: &mut Driver, input: CaptureInput) -> Vec<Output> {
    d.send(Input::Capture(input))
}

fn start(d: &mut Driver, kind: CaptureKind) -> CaptureId {
    start_for(d, kind, 60_000)
}

fn start_for(d: &mut Driver, kind: CaptureKind, max_ms: u64) -> CaptureId {
    let spec = CaptureSpec {
        kind,
        sources: vec![CaptureSource::Mic],
        role: None,
        language: Some("en".into()),
        vocabulary: vec!["Maya".into()],
        title: None,
    };
    let by = Decider {
        scope: DeciderScope::Shell,
        app: None,
    };
    let start = CaptureInput::Start {
        spec,
        role: SpeechRole::Accurate,
        max_ms,
        by,
    };
    let outs = capture(d, start);
    let id = outs.iter().find_map(|o| match o {
        Output::Event(e) => match &e.event {
            Event::CaptureStart(c) => Some(c.capture.clone()),
            _ => None,
        },
        _ => None,
    });
    id.expect("a capture.start")
}

fn heard(d: &mut Driver, id: &CaptureId, heard: Heard) -> Vec<Output> {
    let capture_ = id.clone();
    capture(
        d,
        CaptureInput::Heard {
            capture: capture_,
            heard,
        },
    )
}

fn said(d: &mut Driver, id: &CaptureId, times: (u64, u64), text: &str) {
    let segment = HeardSegment {
        source: Source::Mic,
        start_ms: times.0,
        end_ms: times.1,
        text: text.into(),
        language: None,
        speech_ms: 0,
        local: None,
        forced: false,
        audio_ms: 0,
        work_ms: 0,
    };
    heard(d, id, Heard::Final(segment));
}

fn stop(d: &mut Driver, id: &CaptureId, discard: bool) -> Vec<Output> {
    let capture_ = id.clone();
    capture(
        d,
        CaptureInput::Stop {
            capture: capture_,
            discard,
        },
    )
}

fn ended(d: &mut Driver, id: &CaptureId, why: EndReason) -> Vec<Output> {
    heard(d, id, Heard::Ended(why))
}

fn place(style: Style) -> Focus {
    Focus {
        app: AppRef {
            id: "org.example.mail".into(),
            name: "Mail".into(),
        },
        field: Some("body".into()),
        secure: false,
        style,
        id: "f1".into(),
    }
}

fn focused(d: &mut Driver, id: &CaptureId, at: Result<Focus, SenseError>) -> Vec<Output> {
    let capture_ = id.clone();
    capture(
        d,
        CaptureInput::Focused {
            capture: capture_,
            at,
        },
    )
}

fn delivered(d: &mut Driver, id: &CaptureId, r: Result<Inserted, SenseError>) -> Vec<Output> {
    let capture_ = id.clone();
    capture(
        d,
        CaptureInput::Delivered {
            capture: capture_,
            result: r,
        },
    )
}

fn handed(outs: &[Output]) -> Option<String> {
    outs.iter().find_map(|o| match o {
        Output::Deliver { text, .. } => Some(text.clone()),
        _ => None,
    })
}

fn stops(outs: &[Output]) -> Vec<(bool, bool)> {
    let stop = |o: &Output| match o {
        Output::StopListening { cancel, focus, .. } => Some((*cancel, *focus)),
        _ => None,
    };
    outs.iter().filter_map(stop).collect()
}

fn ends(events: &[SessionEvent]) -> Vec<CaptureEnd> {
    let end = |e: &SessionEvent| match &e.event {
        Event::CaptureEnd(c) => Some(c.clone()),
        _ => None,
    };
    events.iter().filter_map(end).collect()
}

/// The host is about to type the text.
fn typing(d: &mut Driver, id: &CaptureId) -> Vec<Output> {
    let capture_ = id.clone();
    capture(d, CaptureInput::Typing { capture: capture_ })
}

fn deliveries(events: &[SessionEvent]) -> Vec<CaptureDelivered> {
    let done = |e: &SessionEvent| match &e.event {
        Event::CaptureDelivered(c) => Some(c.clone()),
        _ => None,
    };
    events.iter().filter_map(done).collect()
}

fn driver() -> Driver {
    Driver::new(Vec::new())
}

/// A dictation that said one thing and was stopped.
fn dictated(d: &mut Driver, text: &str) -> CaptureId {
    let id = start(d, CaptureKind::Dictation);
    said(d, &id, (200, 2_000), text);
    d.advance(3_000);
    assert_eq!(stops(&stop(d, &id, false)), [(false, true)]);
    id
}

#[test]
fn a_dictation_is_cleaned_up_typed_and_written_down() {
    let mut d = driver();
    let id = dictated(&mut d, "hi mayya um it works");
    assert_eq!(d.s.captures()[0].phase, CapturePhase::Transcribing);
    said(&mut d, &id, (2_100, 2_900), "see you there");
    assert!(focused(&mut d, &id, Ok(place(Style::Sentences))).is_empty());
    let outs = ended(&mut d, &id, EndReason::Stopped);
    let text = handed(&outs).expect("a text");
    assert!(text.starts_with("Hi Maya"), "{text:?}");
    assert_eq!(d.s.captures()[0].phase, CapturePhase::Inserting);
    let done = Inserted {
        app: place(Style::Sentences).app,
        method: InsertMethod::Paste,
        chars: text.chars().count(),
    };
    delivered(&mut d, &id, Ok(done));

    let end = &ends(d.s.events())[0];
    assert_eq!((&end.reason, end.segments), (&CaptureStop::Stopped, 2));
    assert_eq!(end.speech_ms, 1_800 + 800);
    // From its start to the stop, not to the last word written down.
    assert_eq!(end.duration_ms, 3_200);
    let done = &deliveries(d.s.events())[0];
    assert_eq!(done.outcome, DeliveryOutcome::Ok);
    assert_eq!(done.chars, Some(text.chars().count() as u64));
    assert_eq!(done.text.as_deref(), Some(text.as_str()));
    assert!(d.s.captures().is_empty());
}

#[test]
fn the_text_waits_to_know_where_it_goes() {
    let mut d = driver();
    let id = dictated(&mut d, "run the tests");
    let outs = ended(&mut d, &id, EndReason::Stopped);
    assert_eq!(handed(&outs), None);
    let outs = focused(&mut d, &id, Ok(place(Style::Literal)));
    assert_eq!(handed(&outs).as_deref(), Some("run the tests"));
}

#[test]
fn a_dictation_let_go_at_once_or_thrown_away_types_nothing() {
    let mut d = driver();
    let slip = start(&mut d, CaptureKind::Dictation);
    assert_eq!(stops(&stop(&mut d, &slip, false)), [(true, false)]);
    let thrown = start(&mut d, CaptureKind::Dictation);
    said(&mut d, &thrown, (0, 2_000), "never mind");
    d.advance(3_000);
    assert_eq!(stops(&stop(&mut d, &thrown, true)), [(true, false)]);
    // Escape also works after the key was let go.
    let late = dictated(&mut d, "never mind that");
    assert_eq!(stops(&stop(&mut d, &late, true)), [(true, false)]);
    for end in ends(d.s.events()) {
        assert_eq!(end.reason, CaptureStop::Cancelled);
    }
    assert_eq!(ends(d.s.events()).len(), 3);
    assert!(deliveries(d.s.events()).is_empty());
    // What the listener still says of them is not taken.
    let outs = ended(&mut d, &late, EndReason::Cancelled);
    assert_eq!(outs, [Output::Refused(Refusal::NotOpen)]);
}

#[test]
fn a_spoken_message_may_be_short_and_is_typed_nowhere() {
    let mut d = driver();
    let id = start(&mut d, CaptureKind::VoiceInput);
    assert_eq!(stops(&stop(&mut d, &id, false)), [(false, false)]);
    said(&mut d, &id, (0, 90), "yes");
    ended(&mut d, &id, EndReason::Stopped);
    assert_eq!(ends(d.s.events())[0].reason, CaptureStop::Stopped);
    assert!(deliveries(d.s.events()).is_empty());
    assert!(d.s.captures().is_empty());
}

#[test]
fn nothing_to_type_is_an_empty_delivery() {
    let mut d = driver();
    let id = start(&mut d, CaptureKind::Dictation);
    d.advance(1_000);
    stop(&mut d, &id, false);
    ended(&mut d, &id, EndReason::Stopped);
    // Only a filler: words were heard, and none are left.
    let id = dictated(&mut d, "um");
    focused(&mut d, &id, Ok(place(Style::Sentences)));
    let outs = ended(&mut d, &id, EndReason::Stopped);
    assert_eq!(handed(&outs), None);
    let all = deliveries(d.s.events());
    assert_eq!(all.len(), 2);
    for done in all {
        assert_eq!(done.outcome, DeliveryOutcome::Empty);
        assert_eq!((done.text, done.polish), (None, None));
    }
}

#[test]
fn why_a_text_was_not_typed_decides_what_the_log_says() {
    let cases = [
        (errors::TYPING_MOVED, DeliveryOutcome::Refused, Some(0)),
        (
            errors::TYPING_SECURE_FIELD,
            DeliveryOutcome::Refused,
            Some(0),
        ),
        (
            errors::CAPTURE_NOT_GRANTED,
            DeliveryOutcome::Refused,
            Some(0),
        ),
        (errors::TYPING_FAILED, DeliveryOutcome::Failed, Some(0)),
        (errors::TYPING_UNFINISHED, DeliveryOutcome::Unknown, None),
    ];
    for (code, outcome, chars) in cases {
        let mut d = driver();
        let id = dictated(&mut d, "it works");
        focused(&mut d, &id, Ok(place(Style::Sentences)));
        ended(&mut d, &id, EndReason::Stopped);
        delivered(&mut d, &id, Err(SenseError::new(code, "No.")));
        let done = &deliveries(d.s.events())[0];
        assert_eq!((&done.outcome, done.chars), (&outcome, chars), "{code}");
        assert_eq!(done.text.as_deref(), Some("It works. "));
        assert_eq!(done.error.as_ref().unwrap().code, code);
    }
}

#[test]
fn a_dictation_stops_at_its_longest_time_and_is_typed() {
    let mut d = driver();
    let id = start(&mut d, CaptureKind::Dictation);
    said(&mut d, &id, (0, 2_000), "a long story");
    assert!(stops(&d.tick_at(d.now + 50_000)).is_empty());
    assert_eq!(stops(&d.tick_at(d.now + 10_000)), [(false, true)]);
    focused(&mut d, &id, Ok(place(Style::Sentences)));
    let outs = ended(&mut d, &id, EndReason::Stopped);
    assert!(handed(&outs).is_some());
    assert_eq!(ends(d.s.events())[0].reason, CaptureStop::Limit);
}

#[test]
fn a_helper_that_never_answers_does_not_hold_the_text() {
    let mut d = driver();
    let id = dictated(&mut d, "it works");
    ended(&mut d, &id, EndReason::Stopped);
    d.tick_at(d.now + FOCUS_WAIT_MS);
    let done = deliveries(d.s.events());
    assert_eq!(done[0].outcome, DeliveryOutcome::Failed);

    // Typing that never began left nothing there.
    let id = dictated(&mut d, "not begun");
    focused(&mut d, &id, Ok(place(Style::Sentences)));
    ended(&mut d, &id, EndReason::Stopped);
    d.tick_at(d.now + TYPING_WAIT_MS);
    let done = deliveries(d.s.events());
    assert_eq!(done[1].outcome, DeliveryOutcome::Failed);
    let late = typing(&mut d, &id);
    assert_eq!(late, [Output::Refused(Refusal::NotOpen)]);

    let id = dictated(&mut d, "it works again");
    focused(&mut d, &id, Ok(place(Style::Sentences)));
    ended(&mut d, &id, EndReason::Stopped);
    typing(&mut d, &id);
    d.tick_at(d.now + TYPING_WAIT_MS);
    let done = deliveries(d.s.events());
    assert_eq!(done[2].outcome, DeliveryOutcome::Unknown);
    let late = Err(SenseError::new(errors::TYPING_MOVED, "Late."));
    let outs = delivered(&mut d, &id, late);
    assert_eq!(outs, [Output::Refused(Refusal::NotOpen)]);
}

#[test]
fn escape_works_until_the_text_is_typed() {
    let mut d = driver();
    // Ended, and nobody has said yet where the text goes.
    let id = dictated(&mut d, "never mind");
    ended(&mut d, &id, EndReason::Stopped);
    stop(&mut d, &id, true);
    let outs = focused(&mut d, &id, Ok(place(Style::Sentences)));
    assert_eq!(outs, [Output::Refused(Refusal::NotOpen)]);
    // Handed over, not typed yet.
    let id = dictated(&mut d, "never mind");
    focused(&mut d, &id, Ok(place(Style::Sentences)));
    ended(&mut d, &id, EndReason::Stopped);
    stop(&mut d, &id, true);
    assert_eq!(typing(&mut d, &id), [Output::Refused(Refusal::NotOpen)]);
    let done = deliveries(d.s.events());
    assert_eq!(done.len(), 2);
    for one in &done {
        assert_eq!(
            (&one.outcome, &one.text),
            (&DeliveryOutcome::Refused, &None)
        );
    }
    // Too late.
    let id = dictated(&mut d, "too late");
    focused(&mut d, &id, Ok(place(Style::Sentences)));
    ended(&mut d, &id, EndReason::Stopped);
    assert!(typing(&mut d, &id).is_empty());
    let twice = typing(&mut d, &id);
    assert_eq!(twice, [Output::Refused(Refusal::NotOpen)]);
    let late = stop(&mut d, &id, true);
    assert_eq!(late, [Output::Refused(Refusal::NotOpen)]);
    assert_eq!(deliveries(d.s.events()).len(), 2);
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
    let id = dictated(&mut d, "it works");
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
    let id = dictated(&mut d, "beside the reply");
    focused(&mut d, &id, Ok(place(Style::Sentences)));
    ended(&mut d, &id, EndReason::Stopped);
    d.send(Input::Cancel);
    assert_eq!(d.s.captures().len(), 1, "a turn's stop ends no capture");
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
        let typing = dictated(&mut d, "being typed");
        focused(&mut d, &typing, Ok(place(Style::Sentences)));
        ended(&mut d, &typing, EndReason::Stopped);
        crate::typing(&mut d, &typing);
        let waiting = dictated(&mut d, "not handed over");
        ended(&mut d, &waiting, EndReason::Stopped);
        start(&mut d, CaptureKind::Dictation);
        let outs = match fault {
            true => d.send(Input::Fail(ErrorInfo::new("loop.hang", "It hung."))),
            false => capture(&mut d, CaptureInput::Interrupt),
        };
        assert_eq!(stops(&outs), [(true, false)]);
        assert!(d.s.captures().is_empty());
        let done = deliveries(d.s.events());
        let outcomes: Vec<_> = done.iter().map(|d| d.outcome.clone()).collect();
        assert_eq!(
            outcomes,
            [DeliveryOutcome::Unknown, DeliveryOutcome::Failed]
        );
        assert_eq!(ends(d.s.events())[2].reason, CaptureStop::Failed);
    }
}

fn reload(d: &Driver, events: Vec<SessionEvent>) -> Session {
    let cfg = Config::new(preset("test"), None, Vec::new());
    Session::resume(cfg, d.s.id().clone(), events, d.now + 1_000).0
}

#[test]
fn a_restart_completes_the_log_of_every_capture_once() {
    let mut d = driver();
    let typing = dictated(&mut d, "being typed");
    focused(&mut d, &typing, Ok(place(Style::Sentences)));
    ended(&mut d, &typing, EndReason::Stopped);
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
        (&typing, &DeliveryOutcome::Unknown)
    );
    assert_eq!(done[0].text.as_deref(), Some("Being typed. "));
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
