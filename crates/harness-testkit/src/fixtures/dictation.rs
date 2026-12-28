// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! dictation: the four capture events (schema revision 3).
//!
//! Session 1 holds dictations only: one typed into another app, with a
//! word written the person's way; one not typed because the person had moved
//! on, its text kept; one thrown away; one with nothing to type; one the
//! engine stopped under while it listened, and one while it was typed, both
//! completed when the session was next read. Session 2 is a chat where
//! the person speaks a message while a reply is still being written, so
//! capture events stand inside a turn, and no request holds them.
//! Session 3 is a meeting with two sources that ran to its limit.

use super::build::*;
use super::take::Take;
use crate::recorder::Recorder;
use harness_core::capture::*;
use harness_core::*;

fn dictations(r: &mut Recorder) {
    let s = &interactive(r, "voice", "dictation", Profile::Standard);

    let mut t = Take::start(r, s, "cap_0001", CaptureKind::Dictation);
    t.heard(
        (240, 3_400),
        "hi Maya, um, the twelfth works",
        Some("hi mayya, um, the twelfth works"),
    );
    t.heard((4_300, 5_600), "see you there", None);
    let end = CaptureEnd {
        lost_ms: Some(120),
        dropped: Some(DroppedSegments {
            stock: 1,
            ..Default::default()
        }),
        ..t.end(CaptureStop::Stopped, 6_100)
    };
    t.emit(Event::CaptureEnd(end));
    let typed = "Hi Maya, the twelfth works. See you there. ";
    let done = CaptureDelivered {
        method: Some(InsertMethod::Paste),
        chars: Some(typed.chars().count() as u64),
        ..t.delivered(DeliveryOutcome::Ok, typed)
    };
    t.emit(Event::CaptureDelivered(done));

    r.advance(30_000);
    let mut t = Take::start(r, s, "cap_0002", CaptureKind::Dictation);
    t.heard((180, 1_900), "book the small room", None);
    let end = t.end(CaptureStop::Stopped, 2_200);
    t.emit(Event::CaptureEnd(end));
    let done = CaptureDelivered {
        error: Some(ErrorInfo::new(
            senses::errors::TYPING_MOVED,
            "Another window is in front.",
        )),
        ..t.delivered(DeliveryOutcome::Refused, "Book the small room. ")
    };
    t.emit(Event::CaptureDelivered(done));

    r.advance(5_000);
    let mut t = Take::start(r, s, "cap_0003", CaptureKind::Dictation);
    let end = t.end(CaptureStop::Cancelled, 210);
    t.emit(Event::CaptureEnd(end));

    r.advance(5_000);
    let mut t = Take::start(r, s, "cap_0004", CaptureKind::Dictation);
    let end = CaptureEnd {
        dropped: Some(DroppedSegments {
            empty: 1,
            ..Default::default()
        }),
        ..t.end(CaptureStop::Stopped, 1_400)
    };
    t.emit(Event::CaptureEnd(end));
    let done = CaptureDelivered {
        polish: None,
        text: None,
        ..t.delivered(DeliveryOutcome::Empty, "")
    };
    t.emit(Event::CaptureDelivered(done));

    r.advance(5_000);
    let mut t = Take::start(r, s, "cap_0005", CaptureKind::Dictation);
    t.heard((300, 2_100), "tell the team we moved it", None);
    let end = CaptureEnd {
        error: Some(ErrorInfo::new(
            senses::errors::CAPTURE_INTERRUPTED,
            "The capture was running when the engine stopped.",
        )),
        ..t.end(CaptureStop::Failed, 2_100)
    };
    t.emit(Event::CaptureEnd(end));

    r.advance(5_000);
    let mut t = Take::start(r, s, "cap_0006", CaptureKind::Dictation);
    t.heard((250, 1_800), "thanks for today", None);
    let end = t.end(CaptureStop::Stopped, 2_000);
    t.emit(Event::CaptureEnd(end));
    t.r.advance(20_000);
    let done = CaptureDelivered {
        app: None,
        chars: None,
        error: Some(ErrorInfo::new(
            senses::errors::CAPTURE_INTERRUPTED,
            "The engine stopped before it was known whether the text was typed.",
        )),
        ..t.delivered(DeliveryOutcome::Unknown, "Thanks for today. ")
    };
    t.emit(Event::CaptureDelivered(done));
}

fn meeting(r: &mut Recorder) {
    let s = &interactive(r, "voice", "meeting", Profile::Standard);
    let mut t = Take::start(r, s, "cap_0001", CaptureKind::Meeting);
    if let Some(Event::CaptureStart(c)) = t.r.events.last_mut().map(|e| &mut e.event) {
        c.sources = vec![CaptureSource::Mic, CaptureSource::System];
        c.title = Some("Weekly plan".into());
    }
    let (mic, system) = (CaptureSource::Mic, CaptureSource::System);
    t.heard_from(
        system.clone(),
        (400, 5_000),
        "shall we start with the date",
        None,
    );
    t.heard_from(mic, (3_900, 6_200), "yes, one moment", None);
    t.heard_from(system, (6_400, 8_000), "no hurry", None);
    let end = t.end(CaptureStop::Limit, 8_200);
    t.emit(Event::CaptureEnd(end));
}

fn chat(r: &mut Recorder) {
    let mut s = interactive(r, "chat", "chat", Profile::Standard);
    r.preset_prompt(&mut s, "You are a helpful assistant.");
    r.turn(&mut s, Cause::User, None);
    r.user(&mut s, "What should I pack for a week by the sea?");
    r.step(&mut s, Purpose::Reply, None);
    let mut t = Take::start(r, &s, "cap_0001", CaptureKind::VoiceInput);
    t.heard((200, 1_700), "and for the mountains", None);
    let answer = text("Light clothes, a hat and something warm for the evenings.");
    r.reply(&mut s, answer, StopReason::End, None);
    let mut t = Take {
        r,
        s: &s,
        id: CaptureId::from("cap_0001"),
        n: 1,
        speech_ms: 1_500,
    };
    let end = t.end(CaptureStop::Stopped, 1_900);
    t.emit(Event::CaptureEnd(end));
    r.end_step(&mut s, StepOutcome::Complete);
    r.end_turn(&mut s, TurnStop::Done, None);

    r.turn(&mut s, Cause::User, None);
    r.user(&mut s, "And for the mountains?");
    r.step(&mut s, Purpose::Reply, None);
    let answer = text("Boots, a rain jacket and layers.");
    r.reply(&mut s, answer, StopReason::End, None);
    r.end_step(&mut s, StepOutcome::Complete);
    r.end_turn(&mut s, TurnStop::Done, None);
}

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    dictations(&mut r);
    r.advance(60_000);
    chat(&mut r);
    r.advance(60_000);
    meeting(&mut r);
    r.finish()
}
