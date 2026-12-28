// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a listener holds stays there, a listener that never ends is let
//! go, and a broken speech worker ends the capture.

use super::bench::*;
use harness_core::capture::*;
use harness_core::senses::errors;
use harness_core::*;
use harness_host::*;
use harness_senses::listener::RoleInfo;
use harness_senses::transcript::Source;
use harness_senses::{EndReason, Heard, Listener, ScriptedListener, SenseError, SpeechRole};

fn ear() -> ScriptedListener {
    ScriptedListener::default().with_roles(vec![RoleInfo::ready(SpeechRole::Accurate, true)])
}

fn cancels(b: &Bench) -> usize {
    b.ear.calls().iter().filter(|c| **c == "cancel").count()
}

// T-AUD-01-4: the drain lasts as long as the capture listened, two minutes
// at least (`DRAIN_WAIT_MS`); speech that began after the stop is never
// written, however long it lasts.
#[test]
fn listener_without_ended_is_cut_off_after_its_drain() {
    let b = bench_with(ear().swallow_stop(), true, "dictation");
    let id = b.start().unwrap();
    b.m.advance(1_000);
    b.stop(&id, false).unwrap();
    b.m.advance(119_000);
    assert!(b.ends().is_empty(), "it is still draining");
    assert_eq!(cancels(&b), 0);
    b.m.advance(2_000);
    let end = &b.ends()[0];
    assert_eq!(end.reason, CaptureStop::Failed);
    assert_eq!(end.error.as_ref().unwrap().code, errors::SPEECH_FAILED);
    assert_eq!(cancels(&b), 1, "the listener is told to let go once");
    assert_eq!(b.ear.busy(), None);
}

// T-AUD-16-3
#[test]
fn second_worker_failure_ends_capture_failed() {
    let b = bench();
    b.start().unwrap();
    let source = Source::Mic;
    b.hear(Heard::Lost {
        source,
        at_ms: 0,
        ms: 3_000,
    });
    b.hear(final_(3_000, 4_000, "still here"));
    let broke = SenseError::new(errors::SPEECH_FAILED, "The speech worker stopped twice.");
    b.hear(Heard::Ended(EndReason::Failed(broke)));
    let log = b.m.log(&b.s);
    let gaps: Vec<u64> = log
        .iter()
        .filter_map(|e| match &e.event {
            Event::CaptureGap(g) => Some(g.ms),
            _ => None,
        })
        .collect();
    assert_eq!(gaps, [3_000]);
    let lines = log
        .iter()
        .filter(|e| matches!(e.event, Event::Transcript(_)));
    assert_eq!(lines.count(), 1);
    let end = &b.ends()[0];
    assert_eq!(end.reason, CaptureStop::Failed);
    assert_eq!(end.error.as_ref().unwrap().code, errors::SPEECH_FAILED);
    assert!(b
        .delivered()
        .iter()
        .all(|d| d.outcome != DeliveryOutcome::Ok));
    assert!(b.hand.text().is_empty(), "nothing is typed");
}

// T-AUD-23-1
#[test]
fn planted_audio_bytes_appear_nowhere() {
    let marker = "ZZAUDIOZZ";
    let script = vec![final_(0, 900, "hello"), final_(1_000, 1_900, "world")];
    let b = bench_with(
        ScriptedListener::new(script)
            .with_roles(vec![RoleInfo::ready(SpeechRole::Accurate, true)])
            .marker(marker),
        true,
        "dictation",
    );
    assert_eq!(b.ear.planted(), Some(marker));
    let sub = b.m.host.subscribe(&b.app, &b.s, 0);
    let mut sub = b.m.block_on(sub).unwrap();
    let id = b.start().unwrap();
    b.m.advance(1_000);
    b.stop(&id, false).unwrap();
    b.m.run();
    let log = b.m.log(&b.s);
    let texts: Vec<String> = log
        .iter()
        .filter_map(|e| match &e.event {
            Event::Transcript(t) => Some(t.text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["hello", "world"]);
    let written = serde_json::to_string(&log).unwrap();
    assert!(!written.contains(marker));
    let audit =
        b.m.block_on(b.m.host.activity(&Caller::shell(), None))
            .unwrap();
    assert!(!format!("{audit:?}").contains(marker));
    let mut updates = String::new();
    while let Some(Some(u)) = waiting(sub.next_update()) {
        updates.push_str(&format!("{u:?}"));
    }
    assert!(!updates.is_empty() && !updates.contains(marker));
}

/// What `f` answers now, if it does.
fn waiting<F: std::future::Future>(f: F) -> Option<F::Output> {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match f.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(v) => Some(v),
        std::task::Poll::Pending => None,
    }
}

// T-AUD-23-3: the store holds the session's log and nothing else.
#[test]
fn cancelled_capture_leaves_only_the_log() {
    let b = bench();
    let id = b.start().unwrap();
    b.hear(final_(0, 900, "one"));
    b.hear(final_(1_000, 1_900, "two"));
    b.stop(&id, true).unwrap();
    assert_eq!(b.ends()[0].reason, CaptureStop::Cancelled);
    let sessions = b.m.block_on(b.m.store.list_meta(None, None, 10)).unwrap();
    assert_eq!(sessions.len(), 1);
    let kept =
        b.m.block_on(b.m.blobs.delete_for(std::slice::from_ref(&b.s)));
    assert_eq!(kept.unwrap(), 0, "no blob was written");
    assert_eq!(b.ear.busy(), None);
}

// A grant revoked and issued again between two ticks still ends the
// capture, as it ends a screen watch.
#[test]
fn a_grant_revoked_and_issued_again_ends_the_capture() {
    let b = bench();
    b.start().unwrap();
    b.m.grants.revoke(&"voice".into(), &mic());
    b.grant(mic(), Effect::ReadsPrivateData);
    b.hear(final_(0, 900, "after the revoke"));
    assert_eq!(b.ends()[0].reason, CaptureStop::Revoked);
    let log = b.m.log(&b.s);
    assert!(!log.iter().any(|e| matches!(e.event, Event::Transcript(_))));
}
