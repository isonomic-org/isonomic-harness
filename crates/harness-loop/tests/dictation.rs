// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A dictation's finish in the loop: the start waits for the microphone,
//! the cap and its countdown count from there, an empty capture writes no
//! delivery, and what the host did is written with its notice.

mod common;
use common::captures::*;
use common::*;
use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;
use harness_loop::*;
use harness_preset::Delivery;
use harness_senses::transcript::Source;
use harness_senses::{EndReason, Heard};

fn driver() -> Driver {
    Driver::new(Vec::new())
}

fn phases(outs: &[Output]) -> Vec<CapturePhase> {
    deltas(outs).iter().filter_map(|d| d.phase).collect()
}

fn notices(outs: &[Output]) -> Vec<String> {
    deltas(outs).into_iter().filter_map(|d| d.notice).collect()
}

/// T-DIC-06-2
#[test]
fn starting_phase_until_ready() {
    let mut d = driver();
    let id = start(&mut d, CaptureKind::Dictation);
    assert_eq!(phases(&d.outs), [CapturePhase::Starting]);
    assert_eq!(d.s.captures()[0].phase, CapturePhase::Starting);
    assert_eq!(phases(&ready(&mut d, &id, 80)), [CapturePhase::Listening]);
    // A second Ready changes nothing.
    assert!(phases(&ready(&mut d, &id, 90)).is_empty());
    said(&mut d, &id, (100, 900), "hello");
    stop(&mut d, &id, false);
    ended(&mut d, &id, EndReason::Stopped);
    let end = &ends(d.s.events())[0];
    assert_eq!(end.ready_ms, Some(80));
    assert_eq!(end.evidence.as_ref().unwrap().kind, EvidenceKind::Selected);
}

/// T-DIC-10-2
#[test]
fn empty_capture_writes_no_delivery() {
    let mut d = driver();
    let id = start(&mut d, CaptureKind::Dictation);
    ready(&mut d, &id, 80);
    d.advance(2_000);
    stop(&mut d, &id, false);
    let outs = ended(&mut d, &id, EndReason::Stopped);
    let end = &ends(d.s.events())[0];
    assert_eq!(
        (end.segments, &end.empty),
        (0, &Some(EmptyReason::NoSpeech))
    );
    assert!(deliveries(d.s.events()).is_empty());
    assert!(handed(&outs).is_empty());
    assert_eq!(notices(&outs), ["no_speech"]);
    let types: Vec<_> = d.s.events().iter().map(|e| e.event.type_name()).collect();
    assert!(!types.contains(&"turn.start"), "{types:?}");
    assert!(d.s.captures().is_empty());
}

#[test]
fn a_silent_microphone_says_so() {
    let mut d = driver();
    let id = start(&mut d, CaptureKind::Dictation);
    ready(&mut d, &id, 0);
    let source = Source::Mic;
    heard(
        &mut d,
        &id,
        Heard::Lost {
            source,
            at_ms: 0,
            ms: 3_000,
        },
    );
    d.advance(2_700);
    stop(&mut d, &id, false);
    let outs = ended(&mut d, &id, EndReason::Stopped);
    assert_eq!(ends(d.s.events())[0].empty, Some(EmptyReason::MicSilent));
    assert_eq!(notices(&outs), ["mic_silent"]);
}

/// A dictation with a cap of five minutes, ready at its start, that hears
/// a level every 20 seconds up to 260 seconds.
fn long_one(d: &mut Driver) -> (CaptureId, Millis) {
    let id = start_for(d, CaptureKind::Dictation, 300_000);
    let at = d.now;
    ready(d, &id, 0);
    for s in (20_000..=260_000).step_by(20_000) {
        loud(d, &id, at + s);
    }
    (id, at)
}

/// A level at `t`, so the silence limit waits.
fn loud(d: &mut Driver, id: &CaptureId, t: Millis) {
    d.tick_at(t);
    let source = Source::Mic;
    heard(d, id, Heard::Level { source, level: 40 });
}

/// T-DIC-12-1
#[test]
fn cap_stops_and_delivers() {
    let mut d = driver();
    let (id, at) = long_one(&mut d);
    aimed(&mut d, &id, place("com.example.editor", Style::Sentences));
    loud(&mut d, &id, at + 280_000);
    d.tick_at(at + 299_000);
    said(&mut d, &id, (298_000, 299_000), "hello");
    let early = d.tick_at(at + 299_900);
    assert!(stops(&early).is_empty());
    let outs = d.tick_at(at + 300_000);
    assert_eq!(stops(&outs), [(false, true)]);
    assert_eq!(notices(&outs), ["cap_reached"]);
    assert!(stops(&d.tick_at(at + 300_500)).is_empty(), "once");
    aimed(&mut d, &id, place("com.example.editor", Style::Sentences));
    let outs = ended(&mut d, &id, EndReason::Stopped);
    assert_eq!(ends(d.s.events())[0].reason, CaptureStop::Limit);
    let (generation, text) = handed(&outs).pop().expect("handed over");
    answered(
        &mut d,
        &id,
        generation,
        report(DeliveryOutcome::Inserted, &text),
    );
    assert_eq!(deliveries(d.s.events())[0].text.as_deref(), Some("Hello."));
}

/// T-DIC-12-2
#[test]
fn countdown_values_round_up() {
    let mut d = driver();
    let (id, at) = long_one(&mut d);
    let left = |outs: &[Output]| -> Vec<u16> {
        deltas(outs).iter().filter_map(|d| d.remaining_s).collect()
    };
    assert!(left(&d.tick_at(at + 269_000)).is_empty());
    assert_eq!(left(&d.tick_at(at + 270_000)), [30]);
    assert!(
        left(&d.tick_at(at + 270_800)).is_empty(),
        "30 again: once a value"
    );
    assert_eq!(left(&d.tick_at(at + 271_000)), [29]);
    loud(&mut d, &id, at + 285_000);
    assert_eq!(left(&d.tick_at(at + 299_600)), [1]);
    let outs = d.tick_at(at + 300_000);
    assert!(!left(&outs).contains(&0));
}

#[test]
fn thirty_seconds_of_silence_stop_a_dictation() {
    let mut d = driver();
    let id = start(&mut d, CaptureKind::Dictation);
    let at = d.now;
    // Before its first sound nothing counts.
    assert!(stops(&d.tick_at(at + 1_900)).is_empty());
    ready(&mut d, &id, 1_900);
    let source = Source::Mic;
    d.tick_at(at + 10_000);
    heard(&mut d, &id, Heard::Level { source, level: 5 });
    assert!(stops(&d.tick_at(at + 31_900)).is_empty());
    assert_eq!(stops(&d.tick_at(at + 32_000)), [(false, true)]);
}

/// T-DIC-06-3 (the loop's part)
#[test]
fn a_microphone_that_sends_nothing_in_two_seconds_fails() {
    let mut d = driver();
    let id = start(&mut d, CaptureKind::Dictation);
    let at = d.now;
    assert!(stops(&d.tick_at(at + 1_999)).is_empty());
    assert_eq!(stops(&d.tick_at(at + 2_000)), [(true, false)]);
    let end = &ends(d.s.events())[0];
    assert_eq!((&end.capture, &end.reason), (&id, &CaptureStop::Failed));
    assert_eq!(end.error.as_ref().unwrap().code, errors::SENSES_UNAVAILABLE);
    assert!(deliveries(d.s.events()).is_empty());
}

/// T-DIC-08-3
#[test]
fn refused_insert_emits_not_inserted_notice() {
    for code in [
        errors::TYPING_MOVED,
        errors::TYPING_FAILED,
        errors::TYPING_NO_FIELD,
    ] {
        let mut d = driver();
        let (id, outs) = dictated(&mut d, "hello");
        let (generation, text) = handed(&outs).pop().expect("handed over");
        let refused = DeliveryReport {
            method: None,
            chars: 0,
            error: Some(ErrorInfo::new(code, "No.")),
            ..report(outcome_of(code), &text)
        };
        let outs = answered(&mut d, &id, generation, refused);
        assert_eq!(notices(&outs), ["not_inserted"], "{code}");
    }
}

/// T-DIC-18-3
#[test]
fn refused_insert_is_logged_with_code() {
    for code in [errors::TYPING_SECURE_FIELD, errors::TYPING_PROTECTED_APP] {
        let mut d = driver();
        let (id, outs) = dictated(&mut d, "hello");
        let (generation, text) = handed(&outs).pop().expect("handed over");
        assert_eq!(text, "Hello.");
        let refused = DeliveryReport {
            method: None,
            chars: 0,
            error: Some(ErrorInfo::new(code, "No.")),
            ..report(outcome_of(code), &text)
        };
        let outs = answered(&mut d, &id, generation, refused);
        assert!(handed(&outs).is_empty(), "no second delivery");
        assert_eq!(notices(&outs), ["not_inserted"]);
        assert_eq!(phases(&outs), [CapturePhase::Done]);
        let done = &deliveries(d.s.events())[0];
        assert_eq!(done.outcome, DeliveryOutcome::Refused);
        assert_eq!(done.error.as_ref().unwrap().code, code);
        assert_eq!(
            (done.chars, done.text.as_deref()),
            (Some(0), Some("Hello."))
        );
        assert_eq!(done.polish, Some(Polish::Rules));
        assert_eq!(done.style, Some(Style::Sentences));
    }
}

#[test]
fn a_target_that_refuses_types_nothing() {
    let mut d = driver();
    let id = start(&mut d, CaptureKind::Dictation);
    ready(&mut d, &id, 80);
    said(&mut d, &id, (200, 2_000), "my password");
    stop(&mut d, &id, false);
    let secure = Target {
        refuses: Some(errors::TYPING_SECURE_FIELD),
        ..place("com.example.login", Style::Sentences)
    };
    aimed(&mut d, &id, secure.clone());
    aimed(&mut d, &id, secure);
    let outs = ended(&mut d, &id, EndReason::Stopped);
    assert!(handed(&outs).is_empty());
    let done = &deliveries(d.s.events())[0];
    assert_eq!(done.outcome, DeliveryOutcome::Refused);
    assert_eq!(done.text.as_deref(), Some("My password."));
}

#[test]
fn the_host_answers_outcomes_and_notices() {
    for (outcome, notice) in [
        (DeliveryOutcome::Inserted, None),
        (DeliveryOutcome::Unconfirmed, Some("unconfirmed")),
        (DeliveryOutcome::Kept, Some("not_inserted")),
    ] {
        let mut d = driver();
        let (id, outs) = dictated(&mut d, "it works");
        let (generation, text) = handed(&outs).pop().unwrap();
        // A stale answer is dropped.
        answered(&mut d, &id, generation + 1, report(outcome.clone(), &text));
        assert!(deliveries(d.s.events()).is_empty());
        let outs = answered(&mut d, &id, generation, report(outcome.clone(), &text));
        assert_eq!(notices(&outs).first().map(String::as_str), notice);
        assert_eq!(deliveries(d.s.events())[0].outcome, outcome);
    }
    assert_eq!(outcome_of(errors::TYPING_NO_FIELD), DeliveryOutcome::Kept);
    assert_eq!(
        outcome_of(errors::SENSES_UNAVAILABLE),
        DeliveryOutcome::Kept
    );
    assert_eq!(outcome_of(errors::TYPING_BUSY), DeliveryOutcome::Failed);
    assert_eq!(outcome_of(errors::TYPING_MOVED), DeliveryOutcome::Refused);
}

#[test]
fn the_target_at_the_start_counts_when_the_preset_says_so() {
    let mut cfg = Config::new(preset("test"), None, Vec::new());
    cfg.preset.capture.target = harness_preset::CaptureTarget::Start;
    let mut d = Driver::with(cfg);
    let id = start(&mut d, CaptureKind::Dictation);
    ready(&mut d, &id, 80);
    aimed(&mut d, &id, place("com.apple.MobileSMS", Style::Chat));
    said(&mut d, &id, (200, 2_000), "see you soon");
    stop(&mut d, &id, false);
    aimed(&mut d, &id, place("com.example.editor", Style::Sentences));
    let outs = ended(&mut d, &id, EndReason::Stopped);
    let style = outs.iter().find_map(|o| match o {
        Output::Deliver { style, .. } => Some(style.clone()),
        _ => None,
    });
    assert_eq!(style, Some(Style::Chat));
}

/// T-DIC-19-3
#[test]
fn copy_delivery_never_calls_insert() {
    let mut cfg = Config::new(preset("test"), None, Vec::new());
    cfg.preset.capture.deliver = Delivery::Copy;
    let mut d = Driver::with(cfg);
    let (id, outs) = dictated(&mut d, "hello");
    assert!(handed(&outs).is_empty());
    let copied = outs.iter().find_map(|o| match o {
        Output::Copy {
            generation, text, ..
        } => Some((*generation, text.clone())),
        _ => None,
    });
    let (generation, text) = copied.expect("Output::Copy");
    assert_eq!(text, "Hello.");
    let outs = answered(
        &mut d,
        &id,
        generation,
        report(DeliveryOutcome::Copied, &text),
    );
    assert_eq!(notices(&outs), ["copied"]);
    assert_eq!(deliveries(d.s.events())[0].outcome, DeliveryOutcome::Copied);
}

#[test]
fn a_cancel_after_the_hand_over_is_too_late() {
    let mut d = driver();
    let (id, outs) = dictated(&mut d, "too late");
    let (generation, text) = handed(&outs).pop().unwrap();
    stop(&mut d, &id, true);
    answered(
        &mut d,
        &id,
        generation,
        report(DeliveryOutcome::Inserted, &text),
    );
    assert_eq!(
        deliveries(d.s.events())[0].outcome,
        DeliveryOutcome::Inserted
    );
}

#[test]
fn a_cancel_before_the_target_writes_cancelled() {
    let mut d = driver();
    let id = start(&mut d, CaptureKind::Dictation);
    ready(&mut d, &id, 80);
    said(&mut d, &id, (200, 2_000), "never mind");
    stop(&mut d, &id, false);
    ended(&mut d, &id, EndReason::Stopped);
    stop(&mut d, &id, true);
    let done = &deliveries(d.s.events())[0];
    assert_eq!(done.outcome, DeliveryOutcome::Cancelled);
    assert_eq!((done.chars, done.text.as_deref()), (Some(0), Some("")));
}

#[test]
fn a_redelivery_and_a_redaction_are_written_for_a_dictation_that_is_over() {
    let mut d = driver();
    let (id, outs) = dictated(&mut d, "it works");
    let (generation, text) = handed(&outs).pop().unwrap();
    answered(
        &mut d,
        &id,
        generation,
        report(DeliveryOutcome::Inserted, &text),
    );
    let again = DeliveryReport {
        redelivery: true,
        ..report(DeliveryOutcome::Inserted, "it works")
    };
    answered(&mut d, &id, 0, again);
    let done = deliveries(d.s.events());
    assert_eq!(done.len(), 2);
    assert!(done[1].redelivery && !done[0].redelivery);
    let redact = CaptureInput::Redact {
        capture: id.clone(),
    };
    capture(&mut d, redact);
    let redacted =
        d.s.events()
            .iter()
            .any(|e| matches!(&e.event, Event::CaptureRedacted(r) if r.capture == id));
    assert!(redacted);
    let unknown = CaptureInput::Redact {
        capture: CaptureId::from("cap_9999"),
    };
    let outs = capture(&mut d, unknown);
    assert!(matches!(outs[..], [Output::Refused(Refusal::NotOpen)]));
}

#[test]
fn a_spoken_message_starts_like_a_dictation_and_is_typed_nowhere() {
    let mut d = driver();
    let id = start(&mut d, CaptureKind::VoiceInput);
    assert_eq!(phases(&d.outs), [CapturePhase::Starting]);
    ready(&mut d, &id, 80);
    said(&mut d, &id, (200, 2_000), "hello there");
    stop(&mut d, &id, false);
    let outs = ended(&mut d, &id, EndReason::Stopped);
    assert!(handed(&outs).is_empty());
    assert!(deliveries(d.s.events()).is_empty());
    assert_eq!(ends(d.s.events())[0].ready_ms, Some(80));
}
