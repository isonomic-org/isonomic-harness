// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The listener contract: what every [`Listener`] must do. The scripted
//! listener passes it here; an engine runs the same suite over its own,
//! with a recording in place of the microphone.

use super::{EndReason, Heard, ListenSpec, Listener, ScriptedListener, SpeechRole, SystemScope};
use crate::transcript::{HeardSegment, Source};
use harness_core::capture::{CaptureKind, EchoCancel};
use harness_core::contract::{check_tally, Tally};
use harness_core::future::{next, BoxFuture, BoxStream};
use harness_core::senses::errors;
use harness_core::{CaptureId, SessionId};

/// What the suite needs beside the listener.
pub trait Bench {
    /// The listener under test.
    type Listener: Listener;

    /// A fresh listener that hears, on the microphone, at least two
    /// stretches of speech and then silence, for as long as it listens. The
    /// last stretch is said before the first final is given, so a `stop`
    /// right after that final still owes it.
    fn listener(&self) -> Self::Listener;

    /// What such a capture hears when it is stopped, in order: for each
    /// final, a word that must be in its text. At least two.
    fn finals(&self) -> Vec<String>;

    /// Run a future of the listener to its end.
    fn wait<T>(&self, f: BoxFuture<'_, T>) -> T {
        harness_core::contract::wait(f)
    }
}

/// The scripted listener's bench.
pub struct Scripted;

impl Bench for Scripted {
    type Listener = ScriptedListener;

    fn listener(&self) -> ScriptedListener {
        let said = |start_ms, text: &str| {
            Heard::Final(HeardSegment {
                source: Source::Mic,
                start_ms,
                end_ms: start_ms + 900,
                text: text.into(),
                language: None,
                speech_ms: 0,
                local: None,
                forced: false,
                audio_ms: 0,
                work_ms: 0,
            })
        };
        let level = Heard::Level {
            source: Source::Mic,
            level: 40,
        };
        ScriptedListener::new(vec![level, said(0, "one"), said(1_000, "two")])
            .with_tail(vec![said(2_000, "three")])
    }

    fn finals(&self) -> Vec<String> {
        ["one", "two", "three"].map(String::from).into()
    }
}

/// How many cases the suite has.
pub const CASES: usize = 9;

/// Run the suite; panics at the first case that fails.
pub fn run(bench: &impl Bench) {
    if let Err(why) = check_tally(&tally(bench), CASES, &[]) {
        panic!("{why}");
    }
}

/// Run every case and count them.
pub fn tally(bench: &impl Bench) -> Tally {
    let mut t = Tally::new();
    t.case("stop_gives_all_that_was_said", || stop(bench));
    t.case("cancel_gives_nothing_more", || cancel(bench));
    t.case("a_stopping_capture_can_be_cancelled", || stop_cancel(bench));
    t.case("one_capture_at_a_time", || busy(bench));
    t.case("another_capture_is_left_alone", || other(bench));
    t.case("forget_ends_the_sessions_capture", || forget(bench));
    t.case("a_dropped_stream_frees_the_device", || dropped(bench));
    t.case("the_device_is_held_until_the_end", || held(bench));
    t.case("only_a_served_role_starts", || roles(bench));
    t
}

fn spec(session: &str, capture: &str) -> ListenSpec {
    ListenSpec {
        session: SessionId::from(session),
        capture: CaptureId::from(capture),
        sources: vec![Source::Mic],
        role: SpeechRole::Accurate,
        language: Some("en".into()),
        vocabulary: Vec::new(),
        partials: false,
        echo_cancel: EchoCancel::Off,
        kind: CaptureKind::Dictation,
        device: None,
        start_percent: 50,
        end_percent: 35,
        tail_ms: (200, 600),
        scope: SystemScope::All,
    }
}

type Heards = BoxStream<'static, Heard>;

/// A spec with a role the listener serves.
fn served(l: &impl Listener, session: &str, capture: &str) -> ListenSpec {
    let roles = l.roles();
    let role = roles.first().expect("no role is served").role;
    ListenSpec {
        role,
        ..spec(session, capture)
    }
}

fn start<B: Bench>(b: &B, l: &B::Listener) -> Heards {
    b.wait(l.start(served(l, "ses_a", "cap_0001")))
        .unwrap_or_else(|e| panic!("a free listener must start: {e}"))
}

/// The items up to and with the first final.
fn first<B: Bench>(b: &B, stream: &mut Heards) -> HeardSegment {
    loop {
        match b.wait(Box::pin(next(stream))) {
            Some(Heard::Final(s)) => return s,
            Some(Heard::Ended(why)) => panic!("ended before a final: {why:?}"),
            Some(_) => {}
            None => panic!("the stream ended without `Ended`"),
        }
    }
}

/// The rest of the stream: its finals and why it ended.
fn rest<B: Bench>(b: &B, stream: &mut Heards) -> (Vec<HeardSegment>, EndReason) {
    let mut finals = Vec::new();
    loop {
        match b.wait(Box::pin(next(stream))) {
            Some(Heard::Final(s)) => finals.push(s),
            Some(Heard::Ended(why)) => {
                let after = b.wait(Box::pin(next(stream)));
                assert_eq!(after, None, "`Ended` is the last item");
                return (finals, why);
            }
            Some(_) => {}
            None => panic!("the stream ended without `Ended`"),
        }
    }
}

fn ids() -> (SessionId, CaptureId) {
    (SessionId::from("ses_a"), CaptureId::from("cap_0001"))
}

fn stop(b: &impl Bench) {
    let (l, (s, c)) = (b.listener(), ids());
    let mut stream = start(b, &l);
    let mut finals = vec![first(b, &mut stream)];
    b.wait(l.stop(&s, &c));
    let (more, why) = rest(b, &mut stream);
    assert_eq!(why, EndReason::Stopped);
    assert!(!more.is_empty(), "a stop still gives what it owes");
    finals.extend(more);
    let words = b.finals();
    assert!(words.len() >= 2, "the bench says at least two stretches");
    let heard: Vec<&str> = finals.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(
        heard.len(),
        words.len(),
        "stop loses nothing said: {heard:?}"
    );
    for (text, word) in heard.iter().zip(&words) {
        assert!(text.contains(word.as_str()), "{text:?} lacks {word:?}");
    }
    assert!(finals.iter().all(|f| f.source == Source::Mic));
    for pair in finals.windows(2) {
        assert!(pair[0].end_ms <= pair[1].end_ms, "finals are in order");
    }
    assert!(finals.iter().all(|f| f.start_ms <= f.end_ms));
    assert_eq!(l.busy(), None, "free once it ended");
    let mut again = start(b, &l);
    b.wait(l.cancel(&s, &c));
    rest(b, &mut again);
}

fn cancel(b: &impl Bench) {
    let (l, (s, c)) = (b.listener(), ids());
    let mut stream = start(b, &l);
    first(b, &mut stream);
    b.wait(l.cancel(&s, &c));
    let (finals, why) = rest(b, &mut stream);
    assert_eq!((finals.len(), why), (0, EndReason::Cancelled));
}

fn stop_cancel(b: &impl Bench) {
    let (l, (s, c)) = (b.listener(), ids());
    let mut stream = start(b, &l);
    first(b, &mut stream);
    b.wait(l.stop(&s, &c));
    b.wait(l.cancel(&s, &c));
    let (finals, why) = rest(b, &mut stream);
    assert_eq!((finals.len(), why), (0, EndReason::Cancelled));
    // `forget` cancels a stopping capture too.
    let mut stream = start(b, &l);
    first(b, &mut stream);
    b.wait(l.stop(&s, &c));
    b.wait(l.forget(&[s]));
    let (finals, why) = rest(b, &mut stream);
    assert_eq!((finals.len(), why), (0, EndReason::Cancelled));
}

fn busy(b: &impl Bench) {
    let (l, (s, c)) = (b.listener(), ids());
    let mut stream = start(b, &l);
    assert_eq!(l.busy(), Some((s.clone(), c.clone())));
    match b.wait(l.start(served(&l, "ses_b", "cap_0001"))) {
        Err(e) => assert_eq!(e.code, errors::CAPTURE_BUSY),
        Ok(_) => panic!("two captures listen at once"),
    }
    // The first goes on as if nothing had happened.
    assert_eq!(l.busy(), Some((s.clone(), c.clone())));
    first(b, &mut stream);
    b.wait(l.stop(&s, &c));
    let (finals, why) = rest(b, &mut stream);
    let left = b.finals().len() - 1;
    assert_eq!((finals.len(), why), (left, EndReason::Stopped));
}

fn other(b: &impl Bench) {
    let (l, (s, c)) = (b.listener(), ids());
    let mut stream = start(b, &l);
    let (s2, c2) = (SessionId::from("ses_b"), CaptureId::from("cap_0002"));
    for (session, capture) in [(&s2, &c), (&s, &c2)] {
        b.wait(l.stop(session, capture));
        b.wait(l.cancel(session, capture));
    }
    b.wait(l.forget(&[s2]));
    assert_eq!(l.busy(), Some((s.clone(), c.clone())));
    first(b, &mut stream);
    b.wait(l.stop(&s, &c));
    let (finals, why) = rest(b, &mut stream);
    let left = b.finals().len() - 1;
    assert_eq!((finals.len(), why), (left, EndReason::Stopped));
}

fn dropped(b: &impl Bench) {
    let l = b.listener();
    let mut stream = start(b, &l);
    first(b, &mut stream);
    drop(stream);
    assert_eq!(l.busy(), None, "a dropped stream must free the device");
    drop(start(b, &l));
}

fn held(b: &impl Bench) {
    let (l, (s, c)) = (b.listener(), ids());
    let mut stream = start(b, &l);
    b.wait(l.stop(&s, &c));
    assert_eq!(l.busy(), Some((s, c)), "its `Ended` is not read yet");
    let again = b.wait(l.start(served(&l, "ses_b", "cap_0001")));
    assert_eq!(again.err().map(|e| e.code), Some(errors::CAPTURE_BUSY));
    rest(b, &mut stream);
    assert_eq!(l.busy(), None, "free once it ended");
}

fn roles(b: &impl Bench) {
    let l = b.listener();
    let served = l.roles();
    assert!(!served.is_empty(), "no role is served");
    for role in [SpeechRole::Accurate, SpeechRole::Fast, SpeechRole::Wide] {
        let spec = ListenSpec {
            role,
            ..spec("ses_a", "cap_0001")
        };
        let got = b.wait(l.start(spec)).map(drop).map_err(|e| e.code);
        let want = match served.iter().any(|r| r.role == role) {
            true => Ok(()),
            false => Err(errors::SPEECH_NO_MODEL),
        };
        assert_eq!(got, want, "{role:?}");
    }
}

fn forget(b: &impl Bench) {
    let (l, (s, _)) = (b.listener(), ids());
    let mut stream = start(b, &l);
    b.wait(l.forget(&[s]));
    let (finals, why) = rest(b, &mut stream);
    assert_eq!((finals.len(), why), (0, EndReason::Cancelled));
    assert_eq!(l.busy(), None);
}
