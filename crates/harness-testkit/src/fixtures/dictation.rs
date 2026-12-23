// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! dictation: the four capture events (schema revision 3).
//!
//! Session 1 holds dictations only: one typed into another app, with a
//! word written the person's way; one a password field refused, its text
//! kept; one thrown away; one with nothing to type; one the engine stopped
//! under, sealed when the session was next read. Session 2 is a chat where
//! the person speaks a message while a reply is still being written, so
//! capture events stand inside a turn, and no request holds them.

use super::build::*;
use crate::recorder::{Ctx, Recorder};
use harness_core::capture::*;
use harness_core::*;

struct Take<'a> {
    r: &'a mut Recorder,
    s: &'a Ctx,
    id: CaptureId,
    n: u32,
    speech_ms: u64,
}

impl<'a> Take<'a> {
    fn start(r: &'a mut Recorder, s: &'a Ctx, id: &str, kind: CaptureKind) -> Self {
        let mut take = Take {
            r,
            s,
            id: CaptureId::from(id),
            n: 0,
            speech_ms: 0,
        };
        take.emit(Event::CaptureStart(CaptureStart {
            capture: take.id.clone(),
            kind,
            sources: vec![CaptureSource::Mic],
            role: Some("accurate".into()),
            language: Some("en".into()),
            title: None,
            by: Decider {
                scope: DeciderScope::Shell,
                app: None,
            },
        }));
        take
    }

    /// A capture's events belong to no turn and no step.
    fn emit(&mut self, event: Event) {
        let mut at = self.s.clone();
        (at.turn, at.step) = (None, None);
        self.r.emit(&at, event);
    }

    fn heard(&mut self, (start_ms, end_ms): (u64, u64), text: &str, said: Option<&str>) {
        self.n += 1;
        self.speech_ms += end_ms - start_ms;
        self.r.advance(end_ms - start_ms);
        self.emit(Event::Transcript(Transcript {
            capture: self.id.clone(),
            n: self.n,
            source: CaptureSource::Mic,
            start_ms,
            end_ms,
            text: text.into(),
            said: said.map(Into::into),
            language: Some("en".into()),
        }));
    }

    fn end(&mut self, reason: CaptureStop, duration_ms: u64) -> CaptureEnd {
        CaptureEnd {
            capture: self.id.clone(),
            reason,
            duration_ms,
            speech_ms: self.speech_ms,
            segments: self.n,
            lost_ms: None,
            dropped: None,
            error: None,
        }
    }

    fn delivered(&mut self, outcome: DeliveryOutcome, text: &str) -> CaptureDelivered {
        CaptureDelivered {
            capture: self.id.clone(),
            app: Some(AppRef {
                id: "org.example.mail".into(),
                name: "Mail".into(),
            }),
            method: None,
            chars: 0,
            outcome,
            polish: Polish::Rules,
            text: text.into(),
            error: None,
        }
    }
}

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
        chars: typed.chars().count() as u64,
        ..t.delivered(DeliveryOutcome::Ok, typed)
    };
    t.emit(Event::CaptureDelivered(done));

    r.advance(30_000);
    let mut t = Take::start(r, s, "cap_0002", CaptureKind::Dictation);
    t.heard((180, 1_900), "correct horse battery", None);
    let end = t.end(CaptureStop::Stopped, 2_200);
    t.emit(Event::CaptureEnd(end));
    let done = CaptureDelivered {
        error: Some(ErrorInfo::new(
            senses::errors::TYPING_SECURE_FIELD,
            "This is a password field.",
        )),
        ..t.delivered(DeliveryOutcome::Refused, "Correct horse battery. ")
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
    let done = t.delivered(DeliveryOutcome::Empty, "");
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
    r.finish()
}
