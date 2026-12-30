// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The speaker contract: what every [`Speaker`] must do. The scripted
//! speaker passes it here; an engine runs the same suite over its own,
//! with a recording sink in place of the speakers.

use super::{voice, ScriptedSpeaker, SpeakSpec, Speaker, Spoken, SpokenEnd};
use harness_core::contract::{check_tally, drive, Tally};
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

    /// Let `ms` pass: a real wait unless the bench has a clock of its own.
    fn pass(&self, _speaker: &Self::Speaker, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }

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
pub const CASES: usize = 8;

/// The cases, by name, in the order they run.
const NAMES: [&str; CASES] = [
    "ended_is_last_and_single",
    "runs_to_done",
    "stop_ends_within_200ms",
    "remaining_never_grows_after_synthesis",
    "unknown_voice_is_refused",
    "fourth_utterance_is_busy",
    "forget_ends_stream",
    "dropping_the_stream_keeps_the_sound",
];

/// The cases' names, in the order they run.
pub fn names() -> Vec<&'static str> {
    NAMES.to_vec()
}

/// Run the suite; panics at the first case that fails.
pub fn run(bench: &impl Bench) {
    if let Err(why) = check_tally(&tally(bench), CASES, &[]) {
        panic!("{why}");
    }
}

/// Run every case and count them.
pub fn tally(bench: &impl Bench) -> Tally {
    let mut t = Tally::new();
    t.case(NAMES[0], || single(bench));
    t.case(NAMES[1], || done(bench));
    t.case(NAMES[2], || stopped(bench));
    t.case(NAMES[3], || remaining(bench));
    t.case(NAMES[4], || unknown(bench));
    t.case(NAMES[5], || busy(bench));
    t.case(NAMES[6], || forgotten(bench));
    t.case(NAMES[7], || dropped(bench));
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

/// The rest: how it ended, and each `Remaining`. `Remaining` never
/// grows and nothing follows `Ended`.
fn end_with<B: Bench>(b: &B, sound: &mut Sound) -> (SpokenEnd, Vec<u32>) {
    let mut left = Vec::new();
    loop {
        match b.wait(Box::pin(next(sound))) {
            Some(Spoken::Remaining { ms }) => {
                let last = left.last().copied().unwrap_or(u32::MAX);
                assert!(ms <= last, "`Remaining` grew from {last} to {ms}");
                left.push(ms);
            }
            Some(Spoken::Ended(how)) => {
                let after = b.wait(Box::pin(next(sound)));
                assert!(after.is_none(), "item after Ended: {after:?}");
                return (how, left);
            }
            Some(Spoken::Started) => panic!("a second `Started`"),
            None => panic!("missing Ended"),
        }
    }
}

fn end<B: Bench>(b: &B, sound: &mut Sound) -> SpokenEnd {
    end_with(b, sound).0
}

fn single(b: &impl Bench) {
    let s = b.speaker();
    let mut sound = speak(b, &s, &spec("ses_a", 1));
    started(b, &mut sound);
    b.wait(s.stop(&SessionId::from("ses_a")));
    b.wait(s.stop(&SessionId::from("ses_a")));
    b.wait(s.forget(&[SessionId::from("ses_a")]));
    end(b, &mut sound);
}

fn remaining(b: &impl Bench) {
    let s = b.speaker();
    let mut sound = speak(b, &s, &spec("ses_a", 1));
    started(b, &mut sound);
    b.play(&s);
    let (how, left) = end_with(b, &mut sound);
    assert_eq!(how, SpokenEnd::Done);
    assert!(!left.is_empty(), "no `Remaining` while it played");
}

fn unknown(b: &impl Bench) {
    let s = b.speaker();
    let voices = b.wait(s.voices());
    assert!(!voices.is_empty(), "the bench's speaker has a voice");
    let spec = SpeakSpec {
        voice: Some("no-such-voice".into()),
        ..spec("ses_a", 1)
    };
    match b.wait(s.speak(&spec)) {
        Err(e) => assert_eq!(e.code, errors::SPEECH_NO_VOICE),
        Ok(_) => panic!("an unknown voice is speech.no_voice"),
    }
    assert_eq!(b.wait(s.busy()), None, "nothing plays");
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
    let pass = |ms| b.pass(&s, ms);
    let ses = SessionId::from("ses_a");
    let mut stop = s.stop(&ses);
    let stopping = drive(&mut stop, 200, 10, pass).map(|(_, ms)| ms);
    drop(stop);
    let stopping = stopping.expect("a stop took more than 200 ms");
    let mut ending: BoxFuture<'_, Option<SpokenEnd>> = Box::pin(async {
        loop {
            match next(&mut sound).await {
                Some(Spoken::Ended(how)) => break Some(how),
                Some(_) => {}
                None => break None,
            }
        }
    });
    let ended = drive(&mut ending, 200 - stopping, 10, pass);
    drop(ending);
    let (how, _) = ended.expect("missing Ended within 200 ms of a stop");
    assert_eq!(how, Some(SpokenEnd::Stopped));
    let after = b.wait(Box::pin(next(&mut sound)));
    assert!(after.is_none(), "item after Ended: {after:?}");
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
