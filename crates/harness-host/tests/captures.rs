// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Captures in the host, on a scripted listener and sink: who may start
//! one, what is typed and where, and everything that ends one.

use harness_core::access;
use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;
use harness_host::*;
use harness_senses::dictate::Style;
use harness_senses::sink::Target;
use harness_senses::transcript::{HeardSegment, Source};
use harness_senses::{Heard, Listener, ScriptedListener, ScriptedSink, SenseError};
use harness_senses::{SensesKit, SpeechRole, TextSink};
use harness_toolkit::Standing;
use std::sync::Arc;

struct Bench {
    m: MemoryHost,
    ear: Arc<ScriptedListener>,
    hand: Arc<ScriptedSink>,
    app: Caller,
    s: SessionId,
}

fn scope(kind: ScopeKind, id: &str) -> access::Scope {
    access::Scope {
        kind,
        id: id.into(),
        label: id.into(),
    }
}

fn mic() -> access::Scope {
    scope(ScopeKind::Audio, "mic")
}

fn cursor() -> access::Scope {
    scope(ScopeKind::Typing, "cursor")
}

fn final_(start_ms: u64, end_ms: u64, text: &str) -> Heard {
    Heard::Final(HeardSegment {
        source: Source::Mic,
        start_ms,
        end_ms,
        text: text.into(),
        language: None,
    })
}

fn dictation() -> CaptureSpec {
    CaptureSpec {
        kind: CaptureKind::Dictation,
        sources: vec![CaptureSource::Mic],
        role: None,
        language: Some("en".into()),
        vocabulary: Vec::new(),
        title: None,
    }
}

fn bench_with(ear: ScriptedListener, sink: bool, preset: &str) -> Bench {
    let ear = Arc::new(ear);
    let hand = Arc::new(ScriptedSink::new(Target::Field(Style::Sentences)));
    let typing = sink.then(|| hand.clone() as Arc<dyn TextSink>);
    let m = MemoryHost::builder()
        .kit(SensesKit::new(ear.clone(), typing))
        .build();
    let app = m.caller(&m.app_token("voice", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&app, &preset.into(), Default::default());
    let s = m.block_on(made).unwrap();
    let b = Bench {
        m,
        ear,
        hand,
        app,
        s,
    };
    b.grant(mic(), Effect::ReadsPrivateData);
    b.grant(cursor(), Effect::ModifiesData);
    b
}

fn bench() -> Bench {
    let tail = vec![final_(2_000, 2_900, "see you there")];
    bench_with(
        ScriptedListener::default()
            .with_roles(vec![
                (SpeechRole::Fast, false),
                (SpeechRole::Accurate, true),
            ])
            .with_tail(tail),
        true,
        "dictation",
    )
}

fn code<T: std::fmt::Debug>(r: Result<T, HostError>) -> String {
    match r {
        Err(HostError::Capture { code, .. }) => code,
        other => format!("{other:?}"),
    }
}

impl Bench {
    fn grant(&self, scope: access::Scope, effect: Effect) {
        self.m.grants.issue(Standing {
            app: "voice".into(),
            effect,
            scope,
            ask_first: false,
        });
    }

    fn token(&self) -> Option<UserActionToken> {
        let kind = CaptureKind::Dictation;
        let mic = [CaptureSource::Mic];
        Some(self.m.capture_action(&self.app, &self.s, kind, &mic))
    }

    fn start_with(&self, token: Option<UserActionToken>) -> Result<CaptureId, HostError> {
        let host = &self.m.host;
        self.m
            .block_on(host.start_capture(&self.app, &self.s, dictation(), token))
    }

    fn start(&self) -> Result<CaptureId, HostError> {
        self.start_with(self.token())
    }

    fn stop(&self, id: &CaptureId, discard: bool) -> Result<(), HostError> {
        let host = &self.m.host;
        self.m
            .block_on(host.stop_capture(&self.app, &self.s, id, discard))
    }

    fn hear(&self, heard: Heard) {
        self.ear.hear(heard);
        self.m.run();
    }

    /// The session's capture events, after `capture.start`.
    fn ends(&self) -> Vec<CaptureEnd> {
        let log = self.m.log(&self.s);
        let end = |e: &SessionEvent| match &e.event {
            Event::CaptureEnd(c) => Some(c.clone()),
            _ => None,
        };
        log.iter().filter_map(end).collect()
    }

    fn delivered(&self) -> Vec<CaptureDelivered> {
        let log = self.m.log(&self.s);
        let done = |e: &SessionEvent| match &e.event {
            Event::CaptureDelivered(c) => Some(c.clone()),
            _ => None,
        };
        log.iter().filter_map(done).collect()
    }

    fn open(&self) -> usize {
        self.m.host.list_captures(&self.app).len()
    }

    fn types(&self) -> Vec<&'static str> {
        let log = self.m.log(&self.s);
        let own = log.iter().map(|e| e.event.type_name());
        own.filter(|t| t.starts_with("capture.") || *t == "transcript")
            .map(|t| t.to_owned().leak() as &'static str)
            .collect()
    }

    /// Nothing listens, nothing is open, and the next one can start.
    fn free(&self) {
        assert_eq!(self.ear.busy(), None);
        assert_eq!(self.open(), 0);
        self.start().expect("the next capture starts");
    }
}

#[test]
fn a_dictation_is_typed_where_the_person_is() {
    let b = bench();
    let id = b.start().unwrap();
    let spec = &b.ear.specs()[0];
    assert_eq!((&spec.capture, spec.role), (&id, SpeechRole::Accurate));
    assert_eq!(spec.language.as_deref(), Some("en"));
    assert!(spec.partials && !spec.echo_cancel);
    let listed = &b.m.host.list_captures(&b.app)[0];
    assert_eq!(
        (&listed.capture, &listed.phase),
        (&id, &CapturePhase::Listening)
    );
    b.hear(final_(200, 1_800, "um hello Maya"));
    b.m.advance(3_000);
    b.stop(&id, false).unwrap();
    assert_eq!(
        b.types(),
        [
            "capture.start",
            "transcript",
            "transcript",
            "capture.end",
            "capture.delivered"
        ]
    );
    let done = &b.delivered()[0];
    assert_eq!(done.outcome, DeliveryOutcome::Ok);
    assert_eq!(done.method, Some(InsertMethod::Paste));
    assert_eq!(done.text.as_deref(), Some(b.hand.text().as_str()));
    assert!(b.hand.text().starts_with("Hello Maya"), "{}", b.hand.text());
    let audit = b.m.host.activity(&b.m.caller(&b.m.shell_token()), None);
    let audit = format!("{:?}", b.m.block_on(audit).unwrap());
    assert!(audit.contains("capture.start") && audit.contains("capture.end"));
    assert!(!audit.contains("Maya"), "the audit holds no text");
    assert_eq!(code(b.stop(&id, false)), errors::CAPTURE_UNKNOWN);
    b.free();
}

#[test]
fn only_a_person_starts_one_and_only_the_one_asked_for() {
    let b = bench();
    assert_eq!(b.start_with(None), Err(HostError::MissingUserAction));
    // Used once.
    let token = b.token();
    let id = b.start_with(token.clone()).unwrap();
    b.stop(&id, true).unwrap();
    assert_eq!(b.start_with(token), Err(HostError::MissingUserAction));
    // Too old.
    let old = b.token();
    b.m.advance(10_000);
    assert_eq!(b.start_with(old), Err(HostError::MissingUserAction));
    // For something else.
    let mint =
        |kind, sources: &[CaptureSource]| Some(b.m.capture_action(&b.app, &b.s, kind, sources));
    let both = [CaptureSource::Mic, CaptureSource::System];
    for token in [
        mint(CaptureKind::Meeting, &[CaptureSource::Mic]),
        mint(CaptureKind::Dictation, &both),
        Some(UserActionToken("ua-9-0".into())),
    ] {
        assert_eq!(b.start_with(token), Err(HostError::MissingUserAction));
    }
    // For another session.
    let made =
        b.m.host
            .create_session(&b.app, &"dictation".into(), Default::default());
    let other = b.m.block_on(made).unwrap();
    let source = [CaptureSource::Mic];
    let token =
        b.m.capture_action(&b.app, &other, CaptureKind::Dictation, &source);
    assert_eq!(b.start_with(Some(token)), Err(HostError::MissingUserAction));
    assert_eq!(b.ear.specs().len(), 1);
    // A refusal for another reason leaves the token good.
    b.hand.go_to(Target::Field(Style::Chat));
    b.m.grants.revoke(&"voice".into(), &mic());
    let token = b.token();
    assert_eq!(
        code(b.start_with(token.clone())),
        errors::CAPTURE_NOT_GRANTED
    );
    b.grant(mic(), Effect::ReadsPrivateData);
    b.start_with(token).unwrap();
}

#[test]
fn every_reason_not_to_start_leaves_no_trace() {
    let b = bench();
    let before = b.m.log(&b.s).len();
    let host = &b.m.host;
    let other = b.m.caller(&b.m.app_token("other", AppKind::FirstParty));
    let theirs = host.start_capture(&other, &b.s, dictation(), b.token());
    assert_eq!(b.m.block_on(theirs), Err(HostError::NotFound));
    let view = Caller::app("voice", AppKind::View);
    let theirs = host.start_capture(&view, &b.s, dictation(), b.token());
    assert_eq!(code(b.m.block_on(theirs)), errors::CAPTURE_CALLER);
    let meeting = CaptureSpec {
        kind: CaptureKind::Meeting,
        ..dictation()
    };
    let started = host.start_capture(&b.app, &b.s, meeting, b.token());
    assert_eq!(code(b.m.block_on(started)), errors::CAPTURE_PRESET);
    let wide = CaptureSpec {
        role: Some(SpeechRole::Wide),
        ..dictation()
    };
    let started = host.start_capture(&b.app, &b.s, wide, b.token());
    assert_eq!(code(b.m.block_on(started)), errors::SPEECH_NO_MODEL);
    b.hand.go_to(Target::Secure);
    assert_eq!(code(b.start()), errors::TYPING_SECURE_FIELD);
    b.hand.set_unavailable(true);
    assert_eq!(code(b.start()), errors::SENSES_UNAVAILABLE);
    b.hand.set_unavailable(false);
    b.hand.go_to(Target::Field(Style::Sentences));
    b.m.grants.revoke(&"voice".into(), &cursor());
    assert_eq!(code(b.start()), errors::CAPTURE_NOT_GRANTED);
    b.grant(cursor(), Effect::ModifiesData);
    assert_eq!(b.m.log(&b.s).len(), before);
    assert!(b.ear.specs().is_empty());
    b.start().unwrap();
    assert_eq!(code(b.start()), errors::CAPTURE_BUSY);
}

#[test]
fn what_is_asked_for_has_bounds() {
    let b = bench();
    let many = CaptureSpec {
        vocabulary: vec!["Maya".into(); 201],
        ..dictation()
    };
    let long = CaptureSpec {
        vocabulary: vec!["a".repeat(41).as_str().into()],
        ..dictation()
    };
    let language = CaptureSpec {
        language: Some("e".repeat(36)),
        ..dictation()
    };
    let title = CaptureSpec {
        title: Some("a\nb".into()),
        ..dictation()
    };
    for spec in [many, long, language, title] {
        let started = b.m.host.start_capture(&b.app, &b.s, spec, b.token());
        let answer = b.m.block_on(started);
        assert!(
            matches!(answer, Err(HostError::InvalidInput(_))),
            "{answer:?}"
        );
    }
}

#[test]
fn a_host_that_cannot_hear_or_type_says_so() {
    let b = bench_with(ScriptedListener::new(Vec::new()), false, "dictation");
    assert_eq!(code(b.start()), errors::SENSES_UNAVAILABLE);
    let chat = bench_with(ScriptedListener::new(Vec::new()), true, "chat");
    assert_eq!(code(chat.start()), errors::CAPTURE_PRESET);
    let m = MemoryHost::new();
    let app = m.caller(&m.app_token("voice", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&app, &"dictation".into(), Default::default());
    let s = m.block_on(made).unwrap();
    let started = m.host.start_capture(&app, &s, dictation(), None);
    assert_eq!(code(m.block_on(started)), errors::SENSES_UNAVAILABLE);
}

#[test]
fn a_listener_that_does_not_start_is_in_the_log() {
    let b = bench();
    let no = SenseError::new(errors::SENSES_NOT_PERMITTED, "No microphone.");
    b.ear.refuse(Some(no));
    assert_eq!(code(b.start()), errors::SENSES_NOT_PERMITTED);
    let end = &b.ends()[0];
    assert_eq!(end.reason, CaptureStop::Failed);
    assert_eq!(
        end.error.as_ref().unwrap().code,
        errors::SENSES_NOT_PERMITTED
    );
    b.ear.refuse(None);
    b.free();
}

#[test]
fn escape_and_a_tap_type_nothing() {
    let b = bench();
    let tap = b.start().unwrap();
    b.stop(&tap, false).unwrap();
    let thrown = b.start().unwrap();
    b.hear(final_(0, 1_900, "never mind"));
    b.m.advance(2_000);
    b.stop(&thrown, true).unwrap();
    let ends = b.ends();
    assert_eq!(ends.len(), 2);
    assert!(ends.iter().all(|e| e.reason == CaptureStop::Cancelled));
    assert!(b.delivered().is_empty());
    assert_eq!(b.hand.text(), "");
    b.free();
}

#[test]
fn text_goes_where_the_person_stopped_or_nowhere() {
    let b = bench();
    let id = b.start().unwrap();
    b.hear(final_(0, 1_900, "the plan"));
    b.m.advance(2_000);
    b.hand.go_to(Target::Secure);
    b.stop(&id, false).unwrap();
    let done = &b.delivered()[0];
    assert_eq!(done.outcome, DeliveryOutcome::Refused);
    let why = &done.error.as_ref().unwrap().code;
    assert_eq!(why, errors::TYPING_SECURE_FIELD);
    assert!(done.text.is_some());
    assert_eq!(b.hand.text(), "");
}

#[test]
fn a_withdrawn_permission_ends_it_at_once() {
    // Before the next words are written down.
    let b = bench();
    b.start().unwrap();
    b.hear(final_(0, 900, "before"));
    b.m.grants.revoke(&"voice".into(), &mic());
    b.hear(final_(1_000, 1_900, "after"));
    assert_eq!(b.types(), ["capture.start", "transcript", "capture.end"]);
    assert_eq!(b.ends()[0].reason, CaptureStop::Revoked);
    b.grant(mic(), Effect::ReadsPrivateData);
    b.free();
    // In silence, by the watchdog.
    b.m.grants.revoke(&"voice".into(), &mic());
    b.m.advance(1_000);
    assert_eq!(b.ends()[1].reason, CaptureStop::Revoked);
    assert_eq!(b.ear.busy(), None);
}

#[test]
fn it_ends_at_its_longest_time_and_is_typed() {
    let b = bench();
    b.start().unwrap();
    b.hear(final_(0, 1_900, "a long story"));
    b.m.advance(20 * 60_000 - 1);
    assert!(b.ends().is_empty());
    b.m.advance(1_000);
    assert_eq!(b.ends()[0].reason, CaptureStop::Limit);
    assert_eq!(b.delivered()[0].outcome, DeliveryOutcome::Ok);
    b.free();
}

#[test]
fn archive_shutdown_and_purge_leave_nothing_listening() {
    let b = bench();
    b.start().unwrap();
    b.m.block_on(b.m.host.archive_session(&b.app, &b.s, true))
        .unwrap();
    let end = &b.ends()[0];
    assert_eq!(
        end.error.as_ref().unwrap().code,
        errors::CAPTURE_INTERRUPTED
    );
    b.free();
    b.m.block_on(b.m.host.shutdown());
    assert_eq!(b.ends().len(), 2);
    b.free();
    let shell = b.m.caller(&b.m.shell_token());
    b.m.block_on(b.m.host.purge(&shell, &"voice".into()))
        .unwrap();
    assert_eq!((b.ear.busy(), b.open()), (None, 0));
    assert!(b.m.log(&b.s).is_empty());
}

#[test]
fn a_failed_session_ends_its_capture() {
    let b = bench();
    b.start().unwrap();
    b.m.inject_panic(&b.s);
    b.hear(final_(0, 900, "boom"));
    b.m.run();
    assert_eq!(b.ends()[0].reason, CaptureStop::Failed);
    assert_eq!((b.ear.busy(), b.open()), (None, 0));
}

#[test]
fn levels_reach_a_subscriber_and_never_the_log() {
    let b = bench();
    let sub = b.m.host.subscribe(&b.app, &b.s, 0);
    let mut sub = b.m.block_on(sub).unwrap();
    b.start().unwrap();
    let before = b.m.log(&b.s).len();
    let source = Source::Mic;
    b.hear(Heard::Level { source, level: 40 });
    assert_eq!(b.m.log(&b.s).len(), before);
    let mut phases = 0;
    loop {
        match b.m.block_on(sub.next_update()) {
            Some(Update::Capture(d)) if d.level.is_some() => {
                assert_eq!(d.level, Some(40));
                break;
            }
            Some(Update::Capture(_)) => phases += 1,
            Some(_) => {}
            None => panic!("the subscription ended"),
        }
    }
    assert_eq!(phases, 1);
}

#[test]
fn a_turn_that_hangs_is_found_while_a_capture_runs() {
    let b = bench();
    b.m.inject_hang(&b.s);
    let input = Input {
        content: vec![Block::text("hello")],
        ..Default::default()
    };
    b.m.block_on(b.m.host.send(&b.app, &b.s, input)).unwrap();
    b.start().unwrap();
    let hang = 301;
    for _ in 0..hang {
        b.m.clock.advance(1_000);
        b.m.spawner.wake_timers();
        b.hear(Heard::Level {
            source: Source::Mic,
            level: 10,
        });
    }
    let log = format!("{:?}", b.m.log(&b.s));
    assert!(log.contains("model.timeout"), "the hang was not seen");
}
