// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The listener contract: what every [`Listener`] must do. The scripted
//! listener passes it here; an engine runs the same suite over its own,
//! with a recording in place of the microphone.

use super::{EndReason, Heard, ListenSpec, Listener, ScriptedListener, SpeechRole};
use crate::transcript::{HeardSegment, Source};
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

    /// How many finals such a capture gives when it is stopped.
    fn finals(&self) -> usize;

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
            })
        };
        let level = Heard::Level {
            source: Source::Mic,
            level: 40,
        };
        ScriptedListener::new(vec![level, said(0, "one"), said(1_000, "two")])
            .with_tail(vec![said(2_000, "three")])
    }

    fn finals(&self) -> usize {
        3
    }
}

/// How many cases the suite has.
pub const CASES: usize = 7;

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
    t.case("a_role_is_served", || {
        assert!(!bench.listener().roles().is_empty(), "no role is served");
    });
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
        echo_cancel: false,
    }
}

type Heards = BoxStream<'static, Heard>;

fn start<B: Bench>(b: &B, l: &B::Listener) -> Heards {
    b.wait(l.start(spec("ses_a", "cap_0001")))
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
    finals.extend(more);
    assert_eq!(why, EndReason::Stopped);
    assert_eq!(finals.len(), b.finals(), "stop loses nothing said");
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
    // It may have finished before the cancel came.
    let (_, why) = rest(b, &mut stream);
    assert!(matches!(why, EndReason::Stopped | EndReason::Cancelled));
}

fn busy(b: &impl Bench) {
    let (l, (s, c)) = (b.listener(), ids());
    let mut stream = start(b, &l);
    assert_eq!(l.busy(), Some((s.clone(), c.clone())));
    match b.wait(l.start(spec("ses_b", "cap_0001"))) {
        Err(e) => assert_eq!(e.code, errors::CAPTURE_BUSY),
        Ok(_) => panic!("two captures listen at once"),
    }
    b.wait(l.cancel(&s, &c));
    rest(b, &mut stream);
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
    b.wait(l.cancel(&s, &c));
    rest(b, &mut stream);
}

fn forget(b: &impl Bench) {
    let (l, (s, _)) = (b.listener(), ids());
    let mut stream = start(b, &l);
    b.wait(l.forget(&[s]));
    assert_eq!(rest(b, &mut stream).1, EndReason::Cancelled);
    assert_eq!(l.busy(), None);
}
