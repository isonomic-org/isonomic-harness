// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A capture a crash left open: loading its session seals it, the
//! listener lets go of it and its mark goes away, again at the next tick
//! when that breaks.

use super::bench::*;
use harness_core::future::BoxStream;
use harness_core::senses::errors;
use harness_core::*;
use harness_log::SessionStore;
use harness_senses::capture::{Indicator, IndicatorKey};
use harness_senses::{Heard, ListenSpec, Listener};
use std::sync::atomic::Ordering::SeqCst;

/// A session whose log ends with an open capture, which the listener
/// still hears and whose mark still shows: its id and the capture's.
fn orphaned(b: &Bench) -> (SessionId, CaptureId, BoxStream<'static, Heard>) {
    let id = b.start().unwrap();
    let events = b.m.log(&b.s);
    let open = events
        .iter()
        .position(|e| matches!(e.event, Event::CaptureStart(_)));
    let other = SessionId::from("ses_zz01");
    let moved: Vec<SessionEvent> = events[..=open.expect("a capture.start")]
        .iter()
        .cloned()
        .map(|e| SessionEvent {
            session: other.clone(),
            ..e
        })
        .collect();
    b.stop(&id, true).unwrap();
    let rows = b.m.block_on(b.m.store.list_meta(None, None, 10)).unwrap();
    let row = harness_log::SessionMeta {
        id: other.clone(),
        ..rows[0].clone()
    };
    b.m.block_on(b.m.store.append(&other, &moved)).unwrap();
    b.m.block_on(SessionStore::put_meta(&*b.m.store, &row))
        .unwrap();
    let spec = ListenSpec {
        session: other.clone(),
        ..b.ear.specs()[0].clone()
    };
    let stream = b.m.block_on(b.ear.start(spec)).unwrap();
    let mark = b.mark.set(&other, &id, IndicatorKey::Listening);
    b.m.block_on(mark).unwrap();
    (other, id, stream)
}

fn cancels(b: &Bench) -> usize {
    b.ear.calls().iter().filter(|c| **c == "cancel").count()
}

fn cleared(b: &Bench, s: &SessionId, c: &CaptureId) -> bool {
    let calls = b.mark.calls();
    calls.last() == Some(&(s.clone(), c.clone(), None))
}

#[test]
fn a_sealed_capture_is_let_go_at_the_listener_and_the_mark() {
    let b = bench();
    let (other, id, stream) = orphaned(&b);
    let before = cancels(&b);
    b.m.block_on(b.m.host.recover()).unwrap();
    let ends = b.m.log(&other);
    let end = ends.iter().find_map(|e| match &e.event {
        Event::CaptureEnd(end) => Some(end.clone()),
        _ => None,
    });
    let error = end.expect("sealed").error.expect("an error");
    assert_eq!(error.code, errors::CAPTURE_INTERRUPTED);
    assert_eq!(cancels(&b), before + 1);
    assert!(cleared(&b, &other, &id));
    drop(stream);
    assert_eq!(b.ear.busy(), None);
}

#[test]
fn a_listener_that_will_not_let_go_is_asked_again_at_the_tick() {
    let b = bench();
    let (other, id, stream) = orphaned(&b);
    let before = cancels(&b);
    b.faults.cancel_panics.store(true, SeqCst);
    b.m.block_on(b.m.host.recover()).unwrap();
    assert!(!cleared(&b, &other, &id), "the mark waits for the next try");
    b.faults.cancel_panics.store(false, SeqCst);
    b.m.advance(1_000);
    assert_eq!(cancels(&b), before + 1);
    assert!(cleared(&b, &other, &id));
    // Let go once: the next tick asks nothing.
    b.m.advance(1_000);
    assert_eq!(cancels(&b), before + 1);
    drop(stream);
}
