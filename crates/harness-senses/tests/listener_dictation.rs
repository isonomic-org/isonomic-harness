// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What dictation needs of a listener: `Ready` first, no tail after a
//! cancel, a silent microphone lost for the whole capture, finals in
//! order, nothing after a cancel, and a fixed language kept.

mod fails;
use fails::failure;
use harness_core::capture::{CaptureKind, EchoCancel};
use harness_core::contract::wait;
use harness_core::future::{next, BoxStream};
use harness_core::{CaptureId, SessionId};
use harness_senses::listener::contract::{self as listening, Bench, Scripted};
use harness_senses::listener::{EndReason, Heard, ListenSpec, Listener, ScriptedListener};
use harness_senses::listener::{SpeechRole, SystemScope};
use harness_senses::transcript::{HeardSegment, Source};

fn spec() -> ListenSpec {
    ListenSpec {
        session: SessionId::from("ses_a"),
        capture: CaptureId::from("cap_0001"),
        sources: vec![Source::Mic],
        role: SpeechRole::Accurate,
        language: None,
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

fn said(start_ms: u64, end_ms: u64, text: &str) -> HeardSegment {
    HeardSegment {
        source: Source::Mic,
        start_ms,
        end_ms,
        text: text.into(),
        ..HeardSegment::default()
    }
}

/// Read `n` items, or up to `Ended`.
fn read(stream: &mut BoxStream<'static, Heard>, n: usize) -> Vec<Heard> {
    let mut out = Vec::new();
    while out.len() < n {
        match wait(Box::pin(next(stream))) {
            Some(h) => {
                let end = matches!(h, Heard::Ended(_));
                out.push(h);
                if end {
                    break;
                }
            }
            None => break,
        }
    }
    out
}

fn ids() -> (SessionId, CaptureId) {
    (SessionId::from("ses_a"), CaptureId::from("cap_0001"))
}

/// The scripted bench with another listener.
struct Custom(fn() -> ScriptedListener);

impl Bench for Custom {
    type Listener = ScriptedListener;
    fn listener(&self) -> ScriptedListener {
        (self.0)()
    }
    fn finals(&self) -> Vec<String> {
        Scripted.finals()
    }
    fn say(&self, l: &ScriptedListener, source: Source, words: &str, ms: u64) {
        Scripted.say(l, source, words, ms)
    }
    fn unplug(&self, l: &ScriptedListener, ms: u64) {
        Scripted.unplug(l, ms)
    }
    fn file(&self, l: &ScriptedListener, long: bool) -> String {
        Scripted.file(l, long)
    }
    fn speech_after_stop(&self, l: &ScriptedListener, ms: u64) -> String {
        Scripted.speech_after_stop(l, ms)
    }
    fn silence(&self, l: &ScriptedListener, ms: u64) {
        Scripted.silence(l, ms)
    }
    fn ran(&self, l: &ScriptedListener) -> u64 {
        Scripted.ran(l)
    }
    fn pass(&self, l: &ScriptedListener, ms: u64) {
        l.pass(ms)
    }
}

/// T-DIC-06-1
#[test]
fn ready_precedes_levels_and_finals() {
    let level = Heard::Level {
        source: Source::Mic,
        level: 40,
    };
    let l = ScriptedListener::new(vec![level.clone(), Heard::Final(said(100, 900, "hi"))]);
    let mut stream = wait(l.start(spec())).expect("a start");
    let mut items = read(&mut stream, 3);
    wait(l.stop(&ids().0, &ids().1));
    items.extend(read(&mut stream, 1));
    assert!(matches!(
        items[0],
        Heard::Ready {
            source: Source::Mic,
            ..
        }
    ));
    assert_eq!(items[1], level);
    assert!(matches!(&items[2], Heard::Final(s) if s.text == "hi"));
    assert_eq!(items[3], Heard::Ended(EndReason::Stopped));

    let early = || {
        let system = Source::System;
        let level = Heard::Level {
            source: system,
            level: 40,
        };
        let ready = Heard::Ready {
            source: system,
            at_ms: 80,
        };
        like_the_bench(vec![level, ready], None)
    };
    let why = failure(|| listening::run_case(&Custom(early), "ready_precedes_items_of_its_source"));
    assert!(why.contains("before its Ready"), "{why}");
}

/// The scripted bench's listener, with `first` heard before its finals
/// and the finals in `language`.
fn like_the_bench(first: Vec<Heard>, language: Option<&str>) -> ScriptedListener {
    let tag = |s: HeardSegment| HeardSegment {
        language: language.map(String::from),
        ..s
    };
    let mut script = first;
    script.push(Heard::Level {
        source: Source::Mic,
        level: 40,
    });
    script.push(Heard::Final(tag(said(0, 900, "one"))));
    script.push(Heard::Final(tag(said(1_000, 1_900, "two"))));
    ScriptedListener::new(script)
        .queued(tag(said(2_000, 2_900, "three")), 2_000)
        .ready_after(1_200)
}

/// T-DIC-07-3
#[test]
fn cancel_has_no_tail() {
    listening::run_case(&Scripted, "cancel_has_no_tail");
    let l = ScriptedListener::new(vec![Heard::Final(said(0, 900, "one"))]);
    l.speech_after_stop(1_000);
    let mut stream = wait(l.start(spec())).expect("a start");
    read(&mut stream, 2);
    l.pass(5_000);
    wait(l.cancel(&ids().0, &ids().1));
    let items = read(&mut stream, 10);
    assert_eq!(items, [Heard::Ended(EndReason::Cancelled)]);
}

/// T-DIC-10-3
#[test]
fn silent_microphone_reports_lost_for_whole_capture() {
    listening::run_case(&Scripted, "silent_microphone_is_lost_for_whole_capture");
    let l = ScriptedListener::new(vec![Heard::Final(said(0, 900, "one"))]);
    l.zeros(3_000);
    let mut stream = wait(l.start(spec())).expect("a start");
    l.pass(3_000);
    wait(l.stop(&ids().0, &ids().1));
    let items = read(&mut stream, 10);
    let want = [
        Heard::Ready {
            source: Source::Mic,
            at_ms: 0,
        },
        Heard::Lost {
            source: Source::Mic,
            at_ms: 0,
            ms: 3_000,
        },
        Heard::Ended(EndReason::Stopped),
    ];
    assert_eq!(items, want);
}

/// T-DIC-11-2
#[test]
fn finals_in_order_and_none_after_ended() {
    let finals = |ends: [u64; 3]| {
        let mut items: Vec<Heard> = ends
            .iter()
            .map(|&e| Heard::Final(said(e - 500, e, "x")))
            .collect();
        items.push(Heard::Ended(EndReason::Stopped));
        items
    };
    let why = listening::check(&finals([1_000, 3_000, 2_000])).expect_err("out of order");
    assert!(why.starts_with("finals out of order"), "{why}");
    assert!(why.contains("end_ms: 2000"), "the third final: {why}");
    listening::check(&finals([1_000, 2_000, 3_000])).expect("sorted passes");
    let mut after = finals([1_000, 2_000, 3_000]);
    after.push(Heard::Final(said(3_500, 4_000, "late")));
    assert_eq!(listening::check(&after), Err("item after Ended".into()));
}

/// T-DIC-13-3
#[test]
fn cancel_yields_no_later_final() {
    let l = ScriptedListener::new(vec![Heard::Final(said(500, 1_000, "first"))]);
    let mut stream = wait(l.start(spec())).expect("a start");
    let items = read(&mut stream, 2);
    assert!(matches!(&items[1], Heard::Final(s) if s.text == "first"));
    l.pass(2_000);
    wait(l.cancel(&ids().0, &ids().1));
    l.hear(Heard::Final(said(2_500, 3_000, "second")));
    assert_eq!(read(&mut stream, 10), [Heard::Ended(EndReason::Cancelled)]);
}

/// T-DIC-28-3
#[test]
fn fixed_language_is_respected() {
    let english = || like_the_bench(Vec::new(), Some("en"));
    let why = failure(|| listening::run_case(&Custom(english), "fixed_language_is_respected"));
    assert!(why.contains("final in another language"), "{why}");
    let german = || like_the_bench(Vec::new(), Some("de"));
    listening::run_case(&Custom(german), "fixed_language_is_respected");
}

#[test]
fn the_suite_has_the_dictation_cases() {
    let names = listening::names();
    assert_eq!(names.len(), 24);
    for case in [
        "cancel_has_no_tail",
        "stop_tail_within_bounds",
        "silent_microphone_is_lost_for_whole_capture",
        "fixed_language_is_respected",
    ] {
        assert!(names.contains(&case), "{case}");
    }
}
