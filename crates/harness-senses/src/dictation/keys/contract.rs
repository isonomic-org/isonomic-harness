// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The key port contract: what every [`KeyPort`] must do. The scripted
//! port passes it here; an engine runs the same suite over the helper.

use super::{default_set, validate, Binding, KeyEdge, KeyFrame, KeyPort, KeyState, ScriptedKeys};
use harness_core::contract::{check_tally, Tally};
use harness_core::future::{next, BoxFuture};

/// What the suite needs beside the port.
pub trait Bench {
    /// The port under test.
    type Port: KeyPort;
    /// A fresh port.
    fn port(&self) -> Self::Port;
    /// The person presses the binding's chord at `at_ms`.
    fn press(&self, port: &Self::Port, binding: Binding, at_ms: u64);
    /// The person releases it at `at_ms`.
    fn release(&self, port: &Self::Port, binding: Binding, at_ms: u64);
    /// Secure keyboard entry puts the binding in this state.
    fn state(&self, port: &Self::Port, binding: Binding, state: KeyState);
    /// The system refuses the next registration.
    fn refuse_next_set(&self, port: &Self::Port);
    /// Run a future of the port to its end.
    fn wait<T>(&self, f: BoxFuture<'_, T>) -> T {
        harness_core::contract::wait(f)
    }
}

/// The scripted port's bench.
pub struct Scripted;

impl Bench for Scripted {
    type Port = ScriptedKeys;

    fn port(&self) -> ScriptedKeys {
        ScriptedKeys::new()
    }

    fn press(&self, port: &ScriptedKeys, binding: Binding, at_ms: u64) {
        port.press(binding, at_ms);
    }

    fn release(&self, port: &ScriptedKeys, binding: Binding, at_ms: u64) {
        port.release(binding, at_ms);
    }

    fn state(&self, port: &ScriptedKeys, binding: Binding, state: KeyState) {
        port.state(binding, state);
    }

    fn refuse_next_set(&self, port: &ScriptedKeys) {
        port.refuse_next_set();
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
pub fn tally<B: Bench>(bench: &B) -> Tally {
    let mut t = Tally::new();
    t.case("key_frames_carry_event_time", || event_time(bench));
    t.case("frames_arrive_in_event_time_order", || in_order(bench));
    t.case("refused_set_keeps_the_old_set", || refused(bench));
    t.case("cancel_frames_only_while_armed", || armed(bench));
    t.case("state_frame_on_change", || states(bench));
    t
}

fn read<B: Bench>(b: &B, port: &B::Port) -> Vec<KeyFrame> {
    let mut stream = port.frames();
    let mut out = Vec::new();
    while let Some(f) = b.wait(Box::pin(next(&mut stream))) {
        out.push(f);
    }
    out
}

fn ready<B: Bench>(b: &B) -> B::Port {
    let port = b.port();
    let set = default_set();
    b.wait(port.set(&set))
        .unwrap_or_else(|e| panic!("the default set registers: {}", e.code));
    port
}

fn edge(binding: Binding, down: bool, at_ms: u64) -> KeyFrame {
    KeyFrame::Edge(KeyEdge {
        binding,
        down,
        at_ms,
        external: false,
    })
}

fn event_time<B: Bench>(b: &B) {
    let port = ready(b);
    b.press(&port, Binding::Dictate, 1_000);
    b.release(&port, Binding::Dictate, 1_400);
    let frames = read(b, &port);
    let want = [
        edge(Binding::Dictate, true, 1_000),
        edge(Binding::Dictate, false, 1_400),
    ];
    assert!(frames == want, "frame time is not event time: {frames:?}");
}

fn in_order<B: Bench>(b: &B) {
    let port = ready(b);
    b.press(&port, Binding::Dictate, 2_000);
    b.press(&port, Binding::DictatePolish, 1_500);
    b.release(&port, Binding::Dictate, 2_600);
    let times: Vec<u64> = read(b, &port).iter().filter_map(KeyFrame::at_ms).collect();
    assert_eq!(times.len(), 3, "every edge arrives");
    assert!(
        times.windows(2).all(|w| w[0] <= w[1]),
        "frames out of event-time order: {times:?}"
    );
}

fn refused<B: Bench>(b: &B) {
    let port = ready(b);
    b.refuse_next_set(&port);
    let paste = [(Binding::PasteLast, validate("f6").expect("f6 is a chord"))];
    let got = b.wait(port.set(&paste)).map_err(|e| e.code);
    assert_eq!(got, Err(harness_core::senses::errors::SENSES_UNAVAILABLE));
    b.press(&port, Binding::Dictate, 10);
    b.press(&port, Binding::PasteLast, 20);
    let frames = read(b, &port);
    assert_eq!(
        frames,
        [edge(Binding::Dictate, true, 10)],
        "the old set stays"
    );
}

fn armed<B: Bench>(b: &B) {
    let port = ready(b);
    b.press(&port, Binding::Cancel, 10);
    assert_eq!(
        read(b, &port),
        [],
        "cancel is not listened for outside a capture"
    );
    b.wait(port.arm_cancel(true));
    b.press(&port, Binding::Cancel, 20);
    assert_eq!(read(b, &port), [edge(Binding::Cancel, true, 20)]);
    b.wait(port.arm_cancel(false));
    b.press(&port, Binding::Cancel, 30);
    assert_eq!(read(b, &port), [], "disarmed");
}

fn states<B: Bench>(b: &B) {
    let port = ready(b);
    let state = |s| KeyFrame::State {
        binding: Binding::Dictate,
        state: s,
    };
    b.state(&port, Binding::Dictate, KeyState::Blocked);
    b.state(&port, Binding::Dictate, KeyState::Blocked);
    assert_eq!(
        read(b, &port),
        [state(KeyState::Blocked)],
        "one frame per change"
    );
    b.state(&port, Binding::Dictate, KeyState::Ok);
    assert_eq!(read(b, &port), [state(KeyState::Ok)]);
}
