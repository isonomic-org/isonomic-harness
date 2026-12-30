// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Shorthands for capture tests: start one, feed what it hears, stop it,
//! and read what it wrote.

use super::Driver;
use harness_core::capture::*;
use harness_core::*;
use harness_loop::*;
use harness_senses::transcript::{HeardSegment, Source};
use harness_senses::{EndReason, Heard, SpeechRole};

pub fn capture(d: &mut Driver, input: CaptureInput) -> Vec<Output> {
    d.send(Input::Capture(input))
}

pub fn start(d: &mut Driver, kind: CaptureKind) -> CaptureId {
    start_for(d, kind, 60_000)
}

pub fn start_for(d: &mut Driver, kind: CaptureKind, max_ms: u64) -> CaptureId {
    let spec = CaptureSpec {
        kind,
        sources: vec![CaptureSource::Mic],
        role: None,
        language: Some("en".into()),
        vocabulary: vec!["Maya".into()],
        title: None,
        dictation: None,
    };
    start_with(d, spec, max_ms, Opened::default())
}

/// Start the capture `spec` asks for, with what the listener opened.
pub fn start_with(d: &mut Driver, spec: CaptureSpec, max_ms: u64, opened: Opened) -> CaptureId {
    let by = Decider {
        scope: DeciderScope::Shell,
        app: None,
    };
    let start = CaptureInput::Start {
        spec,
        role: SpeechRole::Accurate,
        max_ms,
        by,
        opened,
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

pub fn heard(d: &mut Driver, id: &CaptureId, heard: Heard) -> Vec<Output> {
    let capture_ = id.clone();
    capture(
        d,
        CaptureInput::Heard {
            capture: capture_,
            heard,
        },
    )
}

pub fn said(d: &mut Driver, id: &CaptureId, times: (u64, u64), text: &str) {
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

pub fn stop(d: &mut Driver, id: &CaptureId, discard: bool) -> Vec<Output> {
    let capture_ = id.clone();
    capture(
        d,
        CaptureInput::Stop {
            capture: capture_,
            discard,
            notes: None,
        },
    )
}

pub fn ended(d: &mut Driver, id: &CaptureId, why: EndReason) -> Vec<Output> {
    heard(d, id, Heard::Ended(why))
}

pub fn stops(outs: &[Output]) -> Vec<(bool, bool)> {
    let stop = |o: &Output| match o {
        Output::StopListening { cancel, focus, .. } => Some((*cancel, *focus)),
        _ => None,
    };
    outs.iter().filter_map(stop).collect()
}

pub fn ends(events: &[SessionEvent]) -> Vec<CaptureEnd> {
    let end = |e: &SessionEvent| match &e.event {
        Event::CaptureEnd(c) => Some(c.clone()),
        _ => None,
    };
    events.iter().filter_map(end).collect()
}

/// Start a meeting of `sources`; its id and start time.
pub fn meeting(d: &mut Driver, sources: Vec<CaptureSource>, opened: Opened) -> (CaptureId, Millis) {
    let spec = CaptureSpec {
        kind: CaptureKind::Meeting,
        sources,
        role: None,
        language: Some("en".into()),
        vocabulary: Vec::new(),
        title: Some("Weekly".into()),
        dictation: None,
    };
    let id = start_with(d, spec, 14_400_000, opened);
    (id, d.now)
}

pub fn final_of(source: Source, times: (u64, u64), text: &str) -> Heard {
    Heard::Final(HeardSegment {
        source,
        start_ms: times.0,
        end_ms: times.1,
        text: text.into(),
        ..HeardSegment::default()
    })
}

pub fn pause(d: &mut Driver, id: &CaptureId, until: Option<Millis>) -> Vec<Output> {
    let capture_ = id.clone();
    let input = CaptureInput::Paused {
        capture: capture_,
        until,
    };
    capture(d, input)
}

/// Send `input` so that it is taken at `at`.
pub fn at(d: &mut Driver, when: Millis) {
    d.now = when - 100;
}

/// The microphone's first sound, `at_ms` into the capture.
pub fn ready(d: &mut Driver, id: &CaptureId, at_ms: u64) -> Vec<Output> {
    let source = Source::Mic;
    heard(d, id, Heard::Ready { source, at_ms })
}

/// A target in `app` with this style.
pub fn place(app: &str, style: Style) -> Target {
    Target {
        app: Some(AppRef {
            id: app.into(),
            name: app.into(),
        }),
        field: Some("text field".into()),
        style,
        refuses: None,
    }
}

/// The host read the focus.
pub fn aimed(d: &mut Driver, id: &CaptureId, target: Target) -> Vec<Output> {
    let capture_ = id.clone();
    capture(
        d,
        CaptureInput::Target {
            capture: capture_,
            target,
        },
    )
}

/// What the host did with a dictation's text.
pub fn report(outcome: DeliveryOutcome, text: &str) -> DeliveryReport {
    DeliveryReport {
        outcome,
        app: None,
        field: None,
        method: Some(InsertMethod::Element),
        chars: text.chars().count() as u32,
        clipboard: None,
        text: text.into(),
        error: None,
        redelivery: false,
    }
}

/// The host answers an output.
pub fn answered(d: &mut Driver, id: &CaptureId, generation: u32, r: DeliveryReport) -> Vec<Output> {
    let capture_ = id.clone();
    capture(
        d,
        CaptureInput::Delivered {
            capture: capture_,
            generation,
            report: r,
        },
    )
}

/// The texts handed over to insert, with their generations.
pub fn handed(outs: &[Output]) -> Vec<(u32, String)> {
    let deliver = |o: &Output| match o {
        Output::Deliver {
            generation, text, ..
        } => Some((*generation, text.clone())),
        _ => None,
    };
    outs.iter().filter_map(deliver).collect()
}

pub fn deliveries(events: &[SessionEvent]) -> Vec<CaptureDelivered> {
    let done = |e: &SessionEvent| match &e.event {
        Event::CaptureDelivered(c) => Some(c.clone()),
        _ => None,
    };
    events.iter().filter_map(done).collect()
}

/// The live deltas of `outs`.
pub fn deltas(outs: &[Output]) -> Vec<CaptureDelta> {
    let delta = |o: &Output| match o {
        Output::Capture(d) => Some(d.clone()),
        _ => None,
    };
    outs.iter().filter_map(delta).collect()
}

/// A dictation that is ready, said `text`, was aimed at an editor at its
/// start and its stop, and was stopped and ended.
pub fn dictated(d: &mut Driver, text: &str) -> (CaptureId, Vec<Output>) {
    let id = start(d, CaptureKind::Dictation);
    ready(d, &id, 80);
    aimed(d, &id, place("com.example.editor", Style::Sentences));
    said(d, &id, (200, 2_000), text);
    d.advance(3_000);
    assert_eq!(stops(&stop(d, &id, false)), [(false, true)]);
    aimed(d, &id, place("com.example.editor", Style::Sentences));
    let outs = ended(d, &id, EndReason::Stopped);
    (id, outs)
}
