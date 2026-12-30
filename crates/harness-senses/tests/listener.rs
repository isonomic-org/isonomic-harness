// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The listener contract over the scripted listener, its canaries, and
//! the listener's promises case by case.

mod fails;
use fails::failure;
use harness_core::future::{BoxFuture, BoxStream, Stream};
use harness_core::{CaptureId, SessionId};
use harness_senses::listener::contract::{self as listening, Scripted};
use harness_senses::listener::{FileAsk, FileText, ListenerStatus, RoleInfo};
use harness_senses::transcript::{HeardSegment, Source};
use harness_senses::*;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use std::task::{Context, Poll};

// T-AUD-01-1
#[test]
fn scripted_listener_passes_contract() {
    listening::run(&Scripted);
}

#[derive(Clone, Copy, PartialEq)]
enum Wrong {
    /// `cancel` still gives the rest.
    CancelDrains,
    /// The stream closes without `Ended`.
    NoEnded,
    /// Something follows `Ended`.
    AfterEnded,
    /// A gap covers what was said.
    GapOverFinals,
    /// Two finals swap places.
    Swapped,
    /// What was said before the start is heard.
    HeardEarly,
    /// `stop` drops what is not transcribed.
    StopCancels,
    /// `forget` does nothing.
    Remembers,
    /// `cancel` does nothing once `stop` was asked.
    StopIsFinal,
    /// Free as soon as `stop` was asked.
    FreeEarly,
    /// The device stays held when the stream is dropped.
    Holds,
}

struct BadListener {
    good: ScriptedListener,
    wrong: Wrong,
    stopping: AtomicBool,
    /// Said before any start.
    early: Mutex<Vec<String>>,
}

impl Listener for BadListener {
    fn start(&self, spec: ListenSpec) -> BoxFuture<'_, SenseResult<BoxStream<'static, Heard>>> {
        self.stopping.store(false, SeqCst);
        let stream = self.good.start(spec);
        let (wrong, early) = (self.wrong, std::mem::take(&mut *self.early.lock().unwrap()));
        Box::pin(async move {
            let inner = stream.await?;
            let mut held = Vec::new();
            if wrong == Wrong::HeardEarly {
                let said = |text: String| {
                    Heard::Final(HeardSegment {
                        text,
                        ..Default::default()
                    })
                };
                held.extend(early.into_iter().map(said));
            }
            let mapped = Mapped {
                inner: Some(inner),
                wrong,
                held,
                held_final: None,
                done: false,
            };
            Ok(Box::pin(mapped) as _)
        })
    }
    fn stop<'a>(&'a self, s: &'a SessionId, c: &'a CaptureId) -> BoxFuture<'a, ()> {
        match self.wrong {
            Wrong::StopCancels => self.good.cancel(s, c),
            _ => {
                let ours = self.good.busy() == Some((s.clone(), c.clone()));
                self.stopping.fetch_or(ours, SeqCst);
                self.good.stop(s, c)
            }
        }
    }
    fn cancel<'a>(&'a self, s: &'a SessionId, c: &'a CaptureId) -> BoxFuture<'a, ()> {
        match self.wrong {
            Wrong::CancelDrains => self.good.stop(s, c),
            Wrong::StopIsFinal if self.stopping.load(SeqCst) => Box::pin(async {}),
            _ => self.good.cancel(s, c),
        }
    }
    fn roles(&self) -> Vec<RoleInfo> {
        self.good.roles()
    }
    fn busy(&self) -> Option<(SessionId, CaptureId)> {
        match self.wrong {
            Wrong::FreeEarly if self.stopping.load(SeqCst) => None,
            _ => self.good.busy(),
        }
    }
    fn forget<'a>(&'a self, sessions: &'a [SessionId]) -> BoxFuture<'a, ()> {
        match self.wrong {
            Wrong::Remembers => Box::pin(async {}),
            _ => self.good.forget(sessions),
        }
    }
    fn pause<'a>(&'a self, s: &'a SessionId, c: &'a CaptureId) -> BoxFuture<'a, SenseResult<()>> {
        self.good.pause(s, c)
    }
    fn resume<'a>(&'a self, s: &'a SessionId, c: &'a CaptureId) -> BoxFuture<'a, SenseResult<()>> {
        self.good.resume(s, c)
    }
    fn status(&self) -> ListenerStatus {
        self.good.status()
    }
    fn transcribe_file<'a>(&'a self, ask: &'a FileAsk) -> BoxFuture<'a, SenseResult<FileText>> {
        self.good.transcribe_file(ask)
    }
    fn cancel_file<'a>(
        &'a self,
        s: &'a SessionId,
        c: &'a harness_core::CallId,
    ) -> BoxFuture<'a, ()> {
        self.good.cancel_file(s, c)
    }
}

/// The good stream, broken one way.
struct Mapped {
    inner: Option<BoxStream<'static, Heard>>,
    wrong: Wrong,
    /// Items to give before the next of the good stream.
    held: Vec<Heard>,
    /// A final held back to come after the next one.
    held_final: Option<Heard>,
    done: bool,
}

impl Stream for Mapped {
    type Item = Heard;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Heard>> {
        if !self.held.is_empty() {
            return Poll::Ready(Some(self.held.remove(0)));
        }
        if self.done {
            return Poll::Ready(None);
        }
        let Some(inner) = self.inner.as_mut() else {
            return Poll::Ready(None);
        };
        let item = match inner.as_mut().poll_next(cx) {
            Poll::Ready(Some(item)) => item,
            other => return other,
        };
        let wrong = self.wrong;
        Poll::Ready(Some(match (wrong, item) {
            (Wrong::NoEnded, Heard::Ended(_)) => {
                self.done = true;
                return Poll::Ready(None);
            }
            (Wrong::AfterEnded, Heard::Ended(why)) => {
                self.held.push(Heard::Level {
                    source: Source::Mic,
                    level: 1,
                });
                Heard::Ended(why)
            }
            (Wrong::GapOverFinals, Heard::Gap { source, reason, .. }) => Heard::Gap {
                source,
                at_ms: 0,
                ms: 1_000_000,
                reason,
            },
            (Wrong::Swapped, Heard::Final(f)) => match self.held_final.take() {
                None => {
                    self.held_final = Some(Heard::Final(f));
                    Heard::Level {
                        source: Source::Mic,
                        level: 1,
                    }
                }
                Some(before) => {
                    self.held.push(before);
                    Heard::Final(f)
                }
            },
            (Wrong::Swapped, Heard::Ended(why)) => {
                self.held.push(Heard::Ended(why));
                self.held_final.take().unwrap_or(Heard::Level {
                    source: Source::Mic,
                    level: 1,
                })
            }
            (Wrong::Holds, Heard::Ended(why)) => Heard::Ended(why),
            (_, item) => item,
        }))
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        if self.wrong == Wrong::Holds {
            std::mem::forget(self.inner.take());
        }
    }
}

struct BadBench(Wrong);

impl listening::Bench for BadBench {
    type Listener = BadListener;
    fn listener(&self) -> BadListener {
        BadListener {
            good: listening::Bench::listener(&Scripted),
            wrong: self.0,
            stopping: AtomicBool::new(false),
            early: Mutex::new(Vec::new()),
        }
    }
    fn finals(&self) -> Vec<String> {
        listening::Bench::finals(&Scripted)
    }
    fn say(&self, l: &BadListener, source: Source, words: &str, ms: u64) {
        if l.good.busy().is_none() {
            l.early.lock().unwrap().push(words.into());
        }
        Scripted.say(&l.good, source, words, ms)
    }
    fn unplug(&self, l: &BadListener, ms: u64) {
        Scripted.unplug(&l.good, ms)
    }
    fn file(&self, l: &BadListener, long: bool) -> String {
        Scripted.file(&l.good, long)
    }
    fn speech_after_stop(&self, l: &BadListener, ms: u64) -> String {
        Scripted.speech_after_stop(&l.good, ms)
    }
    fn silence(&self, l: &BadListener, ms: u64) {
        Scripted.silence(&l.good, ms)
    }
    fn ran(&self, l: &BadListener) -> u64 {
        Scripted.ran(&l.good)
    }
    fn pass(&self, l: &BadListener, ms: u64) {
        l.good.pass(ms)
    }
}

mod canaries {
    use super::*;

    fn fails_with(wrong: Wrong, message: &str) {
        let why = failure(|| listening::run(&BadBench(wrong)));
        assert!(why.contains(message), "{why}");
    }

    // T-AUD-01-2
    #[test]
    fn canary_final_after_cancel_fails_contract() {
        fails_with(Wrong::CancelDrains, "final after cancel");
    }

    #[test]
    fn six_broken_promises_fail_with_their_messages() {
        fails_with(Wrong::NoEnded, "missing Ended");
        fails_with(Wrong::AfterEnded, "item after Ended");
        fails_with(Wrong::GapOverFinals, "final inside a gap");
        fails_with(Wrong::Swapped, "finals out of order");
        fails_with(Wrong::HeardEarly, "item before start");
    }

    #[test]
    fn other_broken_promises_fail_in_their_case() {
        for (wrong, case) in [
            (Wrong::StopCancels, "ended_is_last_and_single"),
            (Wrong::Remembers, "cancel_during_drain_ends_cancelled"),
            (Wrong::StopIsFinal, "cancel_during_drain_ends_cancelled"),
            (Wrong::FreeEarly, "stop_twice_is_one_end"),
            (Wrong::Holds, "failed_start_leaves_nothing_running"),
        ] {
            let why = failure(|| listening::run(&BadBench(wrong)));
            assert!(why.starts_with(case), "{why}");
        }
    }
}

fn final_of(source: Source, (start_ms, end_ms): (u64, u64), text: &str) -> Heard {
    Heard::Final(HeardSegment {
        source,
        start_ms,
        end_ms,
        text: text.into(),
        ..HeardSegment::default()
    })
}

fn spec() -> ListenSpec {
    ListenSpec {
        session: SessionId::from("ses_a"),
        capture: CaptureId::from("cap_0001"),
        sources: vec![Source::Mic],
        role: SpeechRole::Accurate,
        language: None,
        vocabulary: Vec::new(),
        partials: false,
        echo_cancel: harness_core::capture::EchoCancel::Off,
        kind: harness_core::capture::CaptureKind::Meeting,
        device: None,
        start_percent: 50,
        end_percent: 35,
        tail_ms: (0, 0),
        scope: listener::SystemScope::All,
    }
}

fn poll<T>(f: &mut BoxFuture<'_, T>) -> Poll<T> {
    f.as_mut()
        .poll(&mut Context::from_waker(std::task::Waker::noop()))
}

fn poll_item(s: &mut BoxStream<'static, Heard>) -> Poll<Option<Heard>> {
    s.as_mut()
        .poll_next(&mut Context::from_waker(std::task::Waker::noop()))
}

/// What a stream gives without time passing, `Ready` left out.
fn now_items(s: &mut BoxStream<'static, Heard>) -> Vec<Heard> {
    let mut items = Vec::new();
    while let Poll::Ready(Some(h)) = poll_item(s) {
        if !matches!(h, Heard::Ready { .. }) {
            items.push(h);
        }
    }
    items
}

fn started(l: &ScriptedListener) -> BoxStream<'static, Heard> {
    harness_core::contract::wait(l.start(spec())).expect("starts")
}

fn stop(l: &ScriptedListener) {
    let (s, c) = (SessionId::from("ses_a"), CaptureId::from("cap_0001"));
    harness_core::contract::wait(l.stop(&s, &c));
}

// T-AUD-03-3
#[test]
fn device_loss_keeps_stream_ordered() {
    let source = Source::Mic;
    let l = ScriptedListener::new(vec![
        final_of(source, (0, 900), "one"),
        Heard::Trouble {
            source,
            kind: harness_core::capture::Trouble::DeviceChanged,
        },
        Heard::Lost {
            source,
            at_ms: 1_000,
            ms: 400,
        },
        final_of(source, (1_500, 2_200), "two"),
    ]);
    let mut s = started(&l);
    stop(&l);
    let items = now_items(&mut s);
    let kinds: Vec<&str> = items
        .iter()
        .map(|h| match h {
            Heard::Final(_) => "final",
            Heard::Trouble { .. } => "trouble",
            Heard::Lost { ms: 400, .. } => "lost",
            Heard::Ended(EndReason::Stopped) => "stopped",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["final", "trouble", "lost", "final", "stopped"]);
    assert_eq!(listening::check(&items), Ok(()));
    listening::run_case(&Scripted, "device_loss_keeps_stream_ordered");
}

// T-AUD-14-2
#[test]
fn start_resolves_after_load_or_fails_with_one_code() {
    let l = ScriptedListener::new(Vec::new()).ready_after(1_200);
    let standby = listener::RoleState::Standby;
    assert!(l.roles().iter().all(|r| r.state == standby));
    let mut f = l.start(spec());
    assert!(poll(&mut f).is_pending());
    l.pass(1_199);
    assert!(poll(&mut f).is_pending());
    assert_eq!(l.busy(), None, "nothing listens before the load");
    l.pass(1);
    let Poll::Ready(Ok(mut s)) = poll(&mut f) else {
        panic!("starts once loaded");
    };
    assert!(matches!(
        poll_item(&mut s),
        Poll::Ready(Some(Heard::Ready { .. }))
    ));
    listening::run_case(
        &Scripted,
        "start_resolves_after_load_or_fails_with_one_code",
    );
}

// T-AUD-16-2
#[test]
fn stop_drains_queue_within_bound() {
    let segment = |n: u64, text: &str| HeardSegment {
        source: Source::Mic,
        start_ms: n * 1_000,
        end_ms: n * 1_000 + 900,
        text: text.into(),
        ..HeardSegment::default()
    };
    let l = ScriptedListener::new(Vec::new())
        .queued(segment(0, "one"), 2_000)
        .queued(segment(1, "two"), 2_000)
        .queued(segment(2, "three"), 2_000);
    let mut s = started(&l);
    stop(&l);
    let mut items = now_items(&mut s);
    assert!(items.is_empty(), "nothing is decoded yet");
    for _ in 0..3 {
        l.pass(2_000);
        items.extend(now_items(&mut s));
    }
    let texts: Vec<String> = items
        .iter()
        .filter_map(|h| match h {
            Heard::Final(f) => Some(f.text.clone()),
            Heard::Lost { .. } => Some("lost".into()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["one", "two", "three"]);
    assert_eq!(items.last(), Some(&Heard::Ended(EndReason::Stopped)));
    listening::run_case(&Scripted, "stop_drains_queue_within_bound");
}

// T-AUD-26-2
#[test]
fn failed_start_leaves_nothing_running() {
    let l = ScriptedListener::new(Vec::new());
    let why = "Isonomic is not allowed to use the Microphone yet.";
    let code = harness_core::senses::errors::SENSES_NOT_PERMITTED;
    l.refuse(Some(SenseError::new(code, why)));
    let e = harness_core::contract::wait(l.start(spec()))
        .err()
        .expect("refused");
    assert_eq!(e.code, code);
    assert!(e.message.contains("Microphone"));
    assert_eq!(l.busy(), None);
    listening::run_case(&Scripted, "failed_start_leaves_nothing_running");
}

// T-AUD-27-3
#[test]
fn finals_after_a_gap_start_after_it() {
    let slept = Heard::Gap {
        source: Source::System,
        at_ms: 5_000,
        ms: 120_000,
        reason: harness_core::capture::GapReason::Slept,
    };
    let mut items = vec![
        final_of(Source::System, (0, 4_000), "before"),
        slept,
        final_of(Source::System, (126_000, 129_000), "after"),
        Heard::Ended(EndReason::Stopped),
    ];
    assert_eq!(listening::check(&items), Ok(()));
    items.insert(2, final_of(Source::System, (60_000, 61_000), "asleep"));
    let why = listening::check(&items).expect_err("a canary");
    assert!(why.starts_with("final inside a gap"), "{why}");
    listening::run_case(&Scripted, "finals_after_a_gap_start_after_it");
}

// T-AUD-34-1
#[test]
fn nothing_is_heard_before_start() {
    listening::run_case(&Scripted, "nothing_is_heard_before_start");
}

mod machine {
    use harness_core::capture::{CaptureSource, GapReason};
    use harness_senses::capture::GapMerger;

    // T-AUD-09-3: a silent stretch is a gap, never lost sound.
    #[test]
    fn gap_does_not_count_as_lost() {
        let mut gaps = GapMerger::new("cap_0001".into());
        let silent = gaps.push(Some(CaptureSource::System), 0, 60_000, GapReason::Silent);
        let lost = gaps.push(Some(CaptureSource::Mic), 1_000, 500, GapReason::Lost);
        let all = [silent, lost, gaps.flush()].concat();
        assert_eq!(all.len(), 2);
        assert_eq!(gaps.totals(), (500, 60_000));
    }
}
