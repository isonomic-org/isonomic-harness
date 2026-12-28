// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The speaker contract: what every [`Speaker`] must do. The scripted
//! speaker passes it here; an engine runs the same suite over its own,
//! with a recording sink in place of the speakers.

use super::{voice, ScriptedSpeaker, SpeakSpec, Speaker, Spoken, SpokenEnd};
use harness_core::contract::{check_tally, Tally};
use harness_core::future::{next, BoxFuture, BoxStream};
use harness_core::senses::errors;
use harness_core::SessionId;

/// What the suite needs beside the speaker.
pub trait Bench {
    /// The speaker under test.
    type Speaker: Speaker;

    /// A fresh speaker with at least one voice, on which an utterance of
    /// a sentence or more lasts long enough to be stopped after its
    /// `Started`, and is played to its end when it is not.
    fn speaker(&self) -> Self::Speaker;

    /// Let what is playing now play to its end. Time does that for an
    /// engine; a fake is told.
    fn play(&self, _speaker: &Self::Speaker) {}

    /// Run a future of the speaker to its end.
    fn wait<T>(&self, f: BoxFuture<'_, T>) -> T {
        harness_core::contract::wait(f)
    }
}

/// The scripted speaker's bench: held, so that a case can stop it.
pub struct Scripted;

impl Bench for Scripted {
    type Speaker = ScriptedSpeaker;

    fn speaker(&self) -> ScriptedSpeaker {
        ScriptedSpeaker::new(vec![voice("v1")]).held()
    }

    fn play(&self, speaker: &ScriptedSpeaker) {
        speaker.finish();
    }
}

/// How many cases the suite has.
pub const CASES: usize = 5;

/// Run the suite; panics at the first case that fails.
pub fn run(bench: &impl Bench) {
    if let Err(why) = check_tally(&tally(bench), CASES, &[]) {
        panic!("{why}");
    }
}

/// Run every case and count them.
pub fn tally(bench: &impl Bench) -> Tally {
    let mut t = Tally::new();
    t.case("an_utterance_plays_to_one_end", || done(bench));
    t.case("stop_ends_it_stopped", || stopped(bench));
    t.case("forget_ends_the_sessions_sound", || forgotten(bench));
    t.case("a_session_queues_at_most_three", || busy(bench));
    t.case("a_dropped_stream_is_not_a_stop", || dropped(bench));
    t
}

type Sound = BoxStream<'static, Spoken>;

fn spec(session: &str, n: u32) -> SpeakSpec {
    SpeakSpec {
        session: SessionId::from(session),
        utterance: format!("u{n}"),
        text: "The meeting moved to three. Bring the notes.".into(),
        voice: None,
        rate: 100,
    }
}

fn speak<B: Bench>(b: &B, s: &B::Speaker, spec: &SpeakSpec) -> Sound {
    b.wait(s.speak(spec))
        .unwrap_or_else(|e| panic!("a valid utterance must be queued: {e}"))
}

/// Read up to and with `Started`.
fn started<B: Bench>(b: &B, sound: &mut Sound) {
    match b.wait(Box::pin(next(sound))) {
        Some(Spoken::Started) => {}
        other => panic!("the first item is `Started`, not {other:?}"),
    }
}

/// The rest: how it ended. `Remaining` never grows and nothing follows
/// `Ended`.
fn end<B: Bench>(b: &B, sound: &mut Sound) -> SpokenEnd {
    let mut left = u32::MAX;
    loop {
        match b.wait(Box::pin(next(sound))) {
            Some(Spoken::Remaining { ms }) => {
                assert!(ms <= left, "`Remaining` grew from {left} to {ms}");
                left = ms;
            }
            Some(Spoken::Ended(how)) => {
                let after = b.wait(Box::pin(next(sound)));
                assert!(after.is_none(), "item after Ended: {after:?}");
                return how;
            }
            Some(Spoken::Started) => panic!("a second `Started`"),
            None => panic!("the stream ended without `Ended`"),
        }
    }
}

fn done(b: &impl Bench) {
    let s = b.speaker();
    let mut sound = speak(b, &s, &spec("ses_a", 1));
    started(b, &mut sound);
    b.play(&s);
    assert_eq!(end(b, &mut sound), SpokenEnd::Done);
    assert_eq!(b.wait(s.busy()), None, "quiet once it ended");
}

fn stopped(b: &impl Bench) {
    let s = b.speaker();
    let mut sound = speak(b, &s, &spec("ses_a", 1));
    started(b, &mut sound);
    b.wait(s.stop(&SessionId::from("ses_a")));
    assert_eq!(end(b, &mut sound), SpokenEnd::Stopped);
    assert_eq!(b.wait(s.busy()), None, "quiet once stopped");
}

fn forgotten(b: &impl Bench) {
    let s = b.speaker();
    let mut sound = speak(b, &s, &spec("ses_a", 1));
    started(b, &mut sound);
    b.wait(s.forget(&[SessionId::from("ses_a")]));
    assert_eq!(end(b, &mut sound), SpokenEnd::Stopped);
}

fn busy(b: &impl Bench) {
    let s = b.speaker();
    let mut kept: Vec<Sound> = (1..=3).map(|n| speak(b, &s, &spec("ses_a", n))).collect();
    let queued = |sound: &mut Sound| -> bool {
        matches!(b.wait(Box::pin(next(sound))), Some(Spoken::Started))
    };
    let still: usize = kept.iter_mut().map(|k| usize::from(queued(k))).sum();
    if still == 3 && b.wait(s.busy()).is_some() {
        match b.wait(s.speak(&spec("ses_a", 4))) {
            Err(e) => assert_eq!(e.code, errors::SPEECH_BUSY),
            Ok(_) => panic!("a fourth utterance of a session is speech.busy"),
        }
        let other = b.wait(s.speak(&spec("ses_b", 1)));
        assert!(other.is_ok(), "another session is not counted");
    }
    b.wait(s.forget(&[SessionId::from("ses_a"), SessionId::from("ses_b")]));
}

fn dropped(b: &impl Bench) {
    let s = b.speaker();
    let mut sound = speak(b, &s, &spec("ses_a", 1));
    started(b, &mut sound);
    let playing = b.wait(s.busy());
    drop(sound);
    assert_eq!(
        b.wait(s.busy()),
        playing,
        "dropping the stream stops nothing"
    );
    b.wait(s.stop(&SessionId::from("ses_a")));
}
