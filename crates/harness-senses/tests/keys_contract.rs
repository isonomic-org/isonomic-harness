// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The key port contract over the scripted port, a canary that stamps
//! frames with the time they are read, and the driver over the port.

use harness_core::future::{next, BoxFuture, BoxStream};
use harness_senses::dictation::keys::contract::{self, Bench, Scripted};
use harness_senses::dictation::keys::*;
use std::sync::atomic::{AtomicU64, Ordering};

// T-DIC-03-3
#[test]
fn key_frames_carry_event_time() {
    contract::run(&Scripted);
    assert_eq!(contract::tally(&Scripted).ran, contract::CASES);
}

mod canaries {
    use super::*;

    /// Frames stamped with the time they are read, not when they happened.
    struct ReadTime(ScriptedKeys, AtomicU64);

    impl KeyPort for ReadTime {
        fn set<'a>(&'a self, set: &'a [(Binding, Chord)]) -> BoxFuture<'a, Result<(), KeyError>> {
            self.0.set(set)
        }
        fn arm_cancel(&self, on: bool) -> BoxFuture<'_, ()> {
            self.0.arm_cancel(on)
        }
        fn frames(&self) -> BoxStream<'static, KeyFrame> {
            let mut inner = self.0.frames();
            let mut frames = Vec::new();
            while let Some(f) = harness_core::contract::wait(Box::pin(next(&mut inner))) {
                let read = self.1.fetch_add(7, Ordering::SeqCst);
                frames.push(match f {
                    KeyFrame::Edge(e) => KeyFrame::Edge(KeyEdge { at_ms: read, ..e }),
                    other => other,
                });
            }
            harness_core::future::iter(frames)
        }
    }

    struct Late;

    impl Bench for Late {
        type Port = ReadTime;
        fn port(&self) -> ReadTime {
            ReadTime(ScriptedKeys::new(), AtomicU64::new(5_000))
        }
        fn press(&self, p: &ReadTime, b: Binding, at: u64) {
            p.0.press(b, at);
        }
        fn release(&self, p: &ReadTime, b: Binding, at: u64) {
            p.0.release(b, at);
        }
        fn state(&self, p: &ReadTime, b: Binding, s: KeyState) {
            p.0.state(b, s);
        }
        fn refuse_next_set(&self, p: &ReadTime) {
            p.0.refuse_next_set();
        }
    }

    #[test]
    fn a_port_that_stamps_read_time_fails() {
        let failed = std::panic::catch_unwind(|| contract::run(&Late)).unwrap_err();
        let text = failed.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(text.contains("frame time is not event time"), "{text}");
    }
}

// T-DIC-04-2
#[test]
fn blocked_key_starts_nothing() {
    let port = ScriptedKeys::new();
    harness_core::contract::wait(port.set(&default_set())).unwrap();
    port.state(Binding::Dictate, KeyState::Blocked);
    port.press(Binding::Dictate, 1_000);
    port.release(Binding::Dictate, 1_500);
    let mut driver = KeyDriver::new(KeySettings::default());
    let mut effects = Vec::new();
    let mut frames = port.frames();
    while let Some(f) = harness_core::contract::wait(Box::pin(next(&mut frames))) {
        effects.extend(driver.frame(f));
    }
    effects.extend(driver.tick(2_000));
    assert_eq!(effects, [KeyEffect::Notice("key_blocked")]);
    assert!(!driver.machine().is_busy());
    // A fallback key fires as usual.
    port.state(Binding::Dictate, KeyState::Fallback);
    port.press(Binding::Dictate, 3_000);
    let mut frames = port.frames();
    let mut started = Vec::new();
    while let Some(f) = harness_core::contract::wait(Box::pin(next(&mut frames))) {
        started.extend(driver.frame(f));
    }
    assert!(matches!(
        started[..],
        [KeyEffect::Start {
            pressed_at: 3_000,
            ..
        }]
    ));
}
