// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The listener contract: what every [`Listener`] must do, in 24 cases.
//! The scripted listener passes it here; an engine runs the same suite
//! over its own, with prepared sound in place of the microphone.
//!
//! Each case gets a fresh listener and fails with `backend did not run`
//! when it made no start and no file job on it. A broken promise fails
//! with a fixed message: `missing Ended`, `item after Ended`, `final after
//! cancel`, `final inside a gap`, `finals out of order`, `item before
//! start`, `second start not busy`, `final in another language`.

mod dictation;
mod ends;
mod files;
mod order;

use super::{EndReason, Heard, ListenSpec, Listener, ScriptedListener, SpeechRole, SystemScope};
use crate::transcript::{HeardSegment, Source};
use harness_core::capture::{CaptureKind, EchoCancel, Trouble};
use harness_core::contract::{check_tally, Tally};
use harness_core::future::{BoxFuture, BoxStream};
use harness_core::{CaptureId, SessionId};

pub use order::check;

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

    /// Make `source` carry speech with these words from now, for `ms`, and
    /// let that time pass.
    fn say(&self, listener: &Self::Listener, source: Source, words: &str, ms: u64);

    /// The microphone goes away for `ms` and comes back.
    fn unplug(&self, listener: &Self::Listener, ms: u64);

    /// The path of an audio file the listener reads. With `long`, its job
    /// lasts long enough to be still waiting at the end of the case.
    fn file(&self, listener: &Self::Listener, long: bool) -> String;

    /// The person goes on speaking for `ms` after each stop or cancel from
    /// now; a word that the speech holds.
    fn speech_after_stop(&self, listener: &Self::Listener, ms: u64) -> String;

    /// The next capture's microphone gives only zero samples, for `ms`.
    fn silence(&self, listener: &Self::Listener, ms: u64);

    /// Backend calls made so far: starts and file jobs.
    fn ran(&self, listener: &Self::Listener) -> u64;

    /// Let `ms` pass: a real wait unless the bench has a clock of its own.
    fn pass(&self, _listener: &Self::Listener, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }

    /// A case this bench cannot run, with the reason.
    fn skip(&self, _case: &'static str) -> Option<&'static str> {
        None
    }

    /// Run a future of the listener to its end.
    fn wait<T>(&self, f: BoxFuture<'_, T>) -> T {
        harness_core::contract::wait(f)
    }
}

/// The scripted listener's bench: its roles load in 1,200 ms, and the last
/// stretch takes 2,000 ms to decode after a stop.
pub struct Scripted;

fn said(source: Source, start_ms: u64, ms: u64, text: &str) -> HeardSegment {
    HeardSegment {
        source,
        start_ms,
        end_ms: start_ms + ms,
        text: text.into(),
        ..HeardSegment::default()
    }
}

/// What the bench makes happen comes after the script's three seconds of
/// speech, and after what the script owes: the time now.
fn after_script(l: &ScriptedListener) -> u64 {
    l.pass(3_000u64.saturating_sub(l.elapsed()));
    l.decode_now();
    l.elapsed()
}

impl Bench for Scripted {
    type Listener = ScriptedListener;

    fn listener(&self) -> ScriptedListener {
        let level = Heard::Level {
            source: Source::Mic,
            level: 40,
        };
        let script = vec![
            level,
            Heard::Final(said(Source::Mic, 0, 900, "one")),
            Heard::Final(said(Source::Mic, 1_000, 900, "two")),
        ];
        ScriptedListener::new(script)
            .queued(said(Source::Mic, 2_000, 900, "three"), 2_000)
            .ready_after(1_200)
    }

    fn finals(&self) -> Vec<String> {
        ["one", "two", "three"].map(String::from).into()
    }

    fn say(&self, l: &ScriptedListener, source: Source, words: &str, ms: u64) {
        if l.busy().is_some() {
            let start_ms = after_script(l);
            l.hear(Heard::Final(said(source, start_ms, ms, words)));
        }
        l.pass(ms);
    }

    fn unplug(&self, l: &ScriptedListener, ms: u64) {
        let source = Source::Mic;
        let kind = Trouble::DeviceChanged;
        let at_ms = after_script(l);
        l.hear(Heard::Trouble { source, kind });
        l.hear(Heard::Lost { source, at_ms, ms });
        l.pass(ms);
    }

    fn file(&self, l: &ScriptedListener, long: bool) -> String {
        let text = super::FileText {
            total_s: 60,
            from_s: 0,
            to_s: 60,
            language: Some("en".into()),
            paragraphs: vec![(0, "Welcome.".into())],
        };
        l.file("notes.m4a", Ok(text));
        if long {
            l.file_waiting(usize::MAX);
        }
        "notes.m4a".into()
    }

    fn speech_after_stop(&self, l: &ScriptedListener, ms: u64) -> String {
        l.speech_after_stop(ms);
        "after".into()
    }

    fn silence(&self, l: &ScriptedListener, ms: u64) {
        l.zeros(ms);
    }

    fn ran(&self, l: &ScriptedListener) -> u64 {
        let backend = |c: &&&str| matches!(**c, "start" | "transcribe_file");
        l.calls().iter().filter(backend).count() as u64
    }

    fn pass(&self, l: &ScriptedListener, ms: u64) {
        l.pass(ms);
    }
}

/// A case: it gets the bench and a fresh listener.
type Case<B> = fn(&B, &<B as Bench>::Listener);

fn cases<B: Bench>() -> [(&'static str, Case<B>); CASES] {
    [
        ("ended_is_last_and_single", order::ended_is_last_and_single),
        ("finals_in_order_per_source", order::finals_in_order),
        ("gaps_do_not_overlap_finals", order::gaps_apart),
        ("finals_after_a_gap_start_after_it", order::after_a_gap),
        ("ready_precedes_items_of_its_source", order::ready_first),
        ("nothing_is_heard_before_start", order::nothing_before),
        ("device_loss_keeps_stream_ordered", order::device_loss),
        ("two_sources_stay_apart", order::two_sources),
        ("failed_start_leaves_nothing_running", ends::failed_start),
        (
            "start_resolves_after_load_or_fails_with_one_code",
            ends::load,
        ),
        ("second_start_is_busy", ends::busy),
        ("stop_drains_queue_within_bound", ends::drain),
        ("stop_twice_is_one_end", ends::stop_twice),
        ("cancel_ends_within_200ms_without_finals", ends::cancel),
        ("cancel_during_drain_ends_cancelled", ends::cancel_draining),
        ("pause_and_resume_keep_scope", ends::pause),
        ("forget_cancels", ends::forget),
        (
            "transcribe_file_reports_busy_beyond_four_waiting",
            files::busy,
        ),
        ("cancel_file_ends_job_within_1s", files::cancel),
        ("file_waits_behind_live_capture", files::behind),
        ("cancel_has_no_tail", dictation::cancel_no_tail),
        ("stop_tail_within_bounds", dictation::stop_tail),
        (
            "silent_microphone_is_lost_for_whole_capture",
            dictation::silent_mic,
        ),
        ("fixed_language_is_respected", dictation::fixed_language),
    ]
}

/// How many cases the suite has.
pub const CASES: usize = 24;

/// The cases' names, in the order they run.
pub fn names() -> Vec<&'static str> {
    cases::<Scripted>().map(|(name, _)| name).into()
}

/// Run the suite; panics at the first case that fails, and when a case
/// was skipped.
pub fn run(bench: &impl Bench) {
    if let Err(why) = check_tally(&tally(bench), CASES, &[]) {
        panic!("{why}");
    }
}

/// Run every case the bench does not skip, and count them.
pub fn tally<B: Bench>(bench: &B) -> Tally {
    let mut t = Tally::new();
    for (name, case) in cases::<B>() {
        match bench.skip(name) {
            Some(why) => t.skip(name, why),
            None => t.case(name, || one(bench, case)),
        }
    }
    t
}

/// Run the case `name` alone; panics when it fails or does not exist.
pub fn run_case<B: Bench>(bench: &B, name: &str) {
    let found = cases::<B>().into_iter().find(|(n, _)| *n == name);
    let (name, case) = found.unwrap_or_else(|| panic!("no case {name}"));
    Tally::new().case(name, || one(bench, case));
}

fn one<B: Bench>(b: &B, case: Case<B>) {
    let l = b.listener();
    let before = b.ran(&l);
    case(b, &l);
    assert!(b.ran(&l) > before, "backend did not run");
}

/// How often a case looks again while it waits.
const STEP_MS: u64 = 50;
/// The longest a stop may take to end: the loop's 45 s less a second.
pub(crate) const DRAIN_MS: u64 = 44_000;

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

/// Poll `f` while time passes, for at most `within` ms: its answer and the
/// time it took.
fn drive<B: Bench, T>(
    b: &B,
    l: &B::Listener,
    f: &mut BoxFuture<'_, T>,
    within: u64,
) -> Option<(T, u64)> {
    harness_core::contract::drive(f, within, STEP_MS, |ms| b.pass(l, ms))
}

/// Start `spec` on `l`; it must start once loaded.
fn start_spec<B: Bench>(b: &B, l: &B::Listener, spec: ListenSpec) -> Heards {
    let mut f = l.start(spec);
    let (got, _) = drive(b, l, &mut f, 30_000).expect("a start must answer");
    got.unwrap_or_else(|e| panic!("a free listener must start: {e}"))
}

fn start<B: Bench>(b: &B, l: &B::Listener) -> Heards {
    start_spec(b, l, served(l, "ses_a", "cap_0001"))
}

/// The next item within `within` ms: `None` when the stream closed,
/// `Some(None)` when nothing came.
fn item<B: Bench>(b: &B, l: &B::Listener, s: &mut Heards, within: u64) -> Option<Option<Heard>> {
    let mut f: BoxFuture<'_, Option<Heard>> = Box::pin(harness_core::future::next(s));
    match drive(b, l, &mut f, within) {
        Some((Some(h), _)) => Some(Some(h)),
        Some((None, _)) => None,
        None => Some(None),
    }
}

/// The items up to and with the first final.
fn first<B: Bench>(b: &B, l: &B::Listener, stream: &mut Heards) -> HeardSegment {
    loop {
        match item(b, l, stream, DRAIN_MS) {
            Some(Some(Heard::Final(s))) => return s,
            Some(Some(Heard::Ended(why))) => panic!("ended before a final: {why:?}"),
            Some(Some(_)) => {}
            _ => panic!("missing Ended: no final came"),
        }
    }
}

/// Every item up to and with `Ended`, within `within` ms; nothing may
/// follow it.
fn rest<B: Bench>(b: &B, l: &B::Listener, stream: &mut Heards, within: u64) -> Vec<Heard> {
    rest_in(b, l, stream, within).0
}

/// [`rest`], and the time it took.
fn rest_in<B: Bench>(b: &B, l: &B::Listener, s: &mut Heards, within: u64) -> (Vec<Heard>, u64) {
    let (mut items, mut took) = (Vec::new(), 0);
    loop {
        let mut f: BoxFuture<'_, Option<Heard>> = Box::pin(harness_core::future::next(s));
        let got = drive(b, l, &mut f, within.saturating_sub(took));
        drop(f);
        let Some((got, waited)) = got else {
            panic!("missing Ended within {within} ms");
        };
        took += waited;
        match got {
            Some(Heard::Ended(why)) => {
                items.push(Heard::Ended(why));
                if let Some(Some(after)) = item(b, l, s, STEP_MS) {
                    panic!("item after Ended: {after:?}");
                }
                return (items, took);
            }
            Some(h) => items.push(h),
            None => panic!("missing Ended: the stream closed"),
        }
    }
}

fn finals(items: &[Heard]) -> Vec<HeardSegment> {
    let f = |h: &Heard| match h {
        Heard::Final(s) => Some(s.clone()),
        _ => None,
    };
    items.iter().filter_map(f).collect()
}

fn ended(items: &[Heard]) -> EndReason {
    match items.last() {
        Some(Heard::Ended(why)) => why.clone(),
        other => panic!("missing Ended: {other:?}"),
    }
}

fn ids() -> (SessionId, CaptureId) {
    (SessionId::from("ses_a"), CaptureId::from("cap_0001"))
}

/// Stop the capture and read the rest.
fn stop_all<B: Bench>(b: &B, l: &B::Listener, stream: &mut Heards) -> Vec<Heard> {
    let (s, c) = ids();
    b.wait(l.stop(&s, &c));
    rest(b, l, stream, DRAIN_MS)
}
