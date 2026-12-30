// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::dictation::keys::KeyEffect::*;

const D: Binding = Binding::Dictate;

fn machine(mode: Mode, double_tap_lock: bool) -> KeyMachine {
    KeyMachine::new(KeySettings {
        mode,
        double_tap_lock,
        ..KeySettings::default()
    })
}

fn down(m: &mut KeyMachine, at_ms: u64) -> Vec<KeyEffect> {
    m.edge(KeyEdge {
        binding: D,
        down: true,
        at_ms,
        external: false,
    })
}

fn up(m: &mut KeyMachine, at_ms: u64) -> Vec<KeyEffect> {
    m.edge(KeyEdge {
        binding: D,
        down: false,
        at_ms,
        external: false,
    })
}

fn started(at: u64, locked: bool) -> Vec<KeyEffect> {
    vec![Start {
        binding: D,
        pressed_at: at,
        locked,
        polish: false,
    }]
}

// T-DIC-01-1
#[test]
fn hold_or_tap_short_tap_locks_until_next_press() {
    let mut m = machine(Mode::HoldOrTap, false);
    assert_eq!(down(&mut m, 0), started(0, false));
    assert_eq!(up(&mut m, 120), vec![]);
    assert!(m.wants_tick());
    assert_eq!(m.tick(170), vec![Lock { binding: D }]);
    assert!(m.is_locked());
    assert_eq!(up(&mut m, 4_000), vec![]);
    assert_eq!(down(&mut m, 5_000), vec![Stop { binding: D }]);
    assert!(m.is_busy());
    assert_eq!(m.finished(6_000), vec![]);
    assert!(!m.is_busy());
}

// T-DIC-01-2
#[test]
fn hold_release_is_deferred_and_cancelled_by_autorepeat() {
    let mut m = machine(Mode::Hold, false);
    assert_eq!(down(&mut m, 0), started(0, false));
    assert_eq!(up(&mut m, 400), vec![]);
    assert_eq!(down(&mut m, 430), vec![]);
    assert_eq!(up(&mut m, 2_000), vec![]);
    assert_eq!(m.tick(2_050), vec![Stop { binding: D }]);
    // A key-down 20 ms after the last is a bounce.
    let mut m = machine(Mode::Toggle, false);
    assert_eq!(down(&mut m, 0), started(0, false));
    assert_eq!(down(&mut m, 20), vec![]);
    let switch = m.edge(KeyEdge {
        binding: D,
        down: true,
        at_ms: 25,
        external: true,
    });
    assert_eq!(switch, vec![Stop { binding: D }]);
}

// T-DIC-01-3
#[test]
fn hold_measured_from_event_time_not_receive_time() {
    let mut m = machine(Mode::HoldOrTap, false);
    down(&mut m, 0);
    // The release happened at 120, and reaches the machine at 700.
    assert_eq!(up(&mut m, 120), vec![]);
    assert_eq!(m.tick(750), vec![Lock { binding: D }]);
    assert!(m.is_locked());
    // In pure hold the same tap is thrown away, and the machine is idle.
    let mut m = machine(Mode::Hold, false);
    down(&mut m, 0);
    up(&mut m, 120);
    assert_eq!(m.tick(750), vec![Discard { binding: D }]);
    assert!(!m.is_busy());
}

// T-DIC-02-1
#[test]
fn double_tap_inside_window_locks() {
    let mut m = machine(Mode::Hold, true);
    assert_eq!(down(&mut m, 0), started(0, false));
    up(&mut m, 100);
    assert_eq!(m.tick(150), vec![Discard { binding: D }]);
    assert_eq!(down(&mut m, 250), started(250, true));
    assert_eq!(up(&mut m, 330), vec![]);
    assert_eq!(m.tick(380), vec![]);
    assert_eq!(down(&mut m, 10_000), vec![Stop { binding: D }]);
}

// T-DIC-02-2
#[test]
fn double_tap_voided_by_other_key() {
    let mut m = machine(Mode::Hold, true);
    down(&mut m, 0);
    up(&mut m, 100);
    m.other_key(150);
    assert_eq!(m.tick(150), vec![Discard { binding: D }]);
    assert_eq!(down(&mut m, 250), started(250, false));
    up(&mut m, 330);
    assert_eq!(m.tick(380), vec![Discard { binding: D }]);
}

// T-DIC-02-3
#[test]
fn triple_tap_discards() {
    let mut m = machine(Mode::Hold, true);
    let mut all = down(&mut m, 0);
    all.extend(up(&mut m, 100));
    all.extend(down(&mut m, 250));
    all.extend(up(&mut m, 330));
    all.extend(down(&mut m, 480));
    assert_eq!(all.last(), Some(&Cancel { binding: D }));
    assert!(!all.iter().any(|e| matches!(e, Stop { .. })));
    assert!(!m.is_busy());
}

// T-DIC-05-2
#[test]
fn press_while_busy_is_remembered_once() {
    let mut m = machine(Mode::Toggle, false);
    down(&mut m, 0);
    assert_eq!(down(&mut m, 50), vec![Stop { binding: D }]);
    m.set(KeySettings {
        mode: Mode::Hold,
        ..KeySettings::default()
    });
    assert_eq!(down(&mut m, 100), vec![]);
    assert_eq!(m.finished(800), started(100, false));
    assert_eq!(up(&mut m, 1_200), vec![]);
    assert_eq!(m.tick(1_250), vec![Stop { binding: D }]);
    // Released long while busy: forgotten. A cancel forgets too.
    assert_eq!(m.finished(1_300), vec![]);
    let mut m = machine(Mode::Toggle, false);
    down(&mut m, 0);
    down(&mut m, 50);
    down(&mut m, 100);
    down(&mut m, 150);
    assert_eq!(
        m.finished(800),
        vec![],
        "a second press in toggle forgets it"
    );
    let mut m = machine(Mode::HoldOrTap, false);
    down(&mut m, 0);
    up(&mut m, 500);
    m.tick(550);
    down(&mut m, 600);
    up(&mut m, 650);
    assert_eq!(
        m.finished(900),
        started(600, true),
        "a short press is a locked start"
    );
}
