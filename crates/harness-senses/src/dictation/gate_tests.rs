// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

// T-DIC-07-1
#[test]
fn tail_grows_while_speech_continues() {
    let mut frames = vec![true; 17];
    frames.extend([false; 20]);
    assert_eq!(tail_end(&frames, (200, 600)), 500);
    assert_eq!(tail_end(&[], (200, 600)), 200);
    // A two-frame gap is speech; a four-frame burst is quiet.
    let mut gap = vec![true; 10];
    gap.extend([false, false]);
    gap.extend([true; 10]);
    assert_eq!(tail_end(&gap, (200, 600)), 600);
    assert_eq!(tail_end(&[true; 4], (200, 600)), 200);
}

// T-DIC-07-2
#[test]
fn tail_is_capped() {
    assert_eq!(tail_end(&[true; 40], (200, 600)), 600);
    assert_eq!(tail_end(&[true; 40], (0, 0)), 0);
}

// T-DIC-10-1
#[test]
fn speech_gate_fixed_and_relative_rules() {
    let a = vec![-70i8; 40];
    let mut b = vec![-75i8; 40];
    b[10..17].iter_mut().for_each(|w| *w = -58);
    let mut c = vec![-75i8; 40];
    c[10..15].iter_mut().for_each(|w| *w = -58);
    assert!(!speech_present(&a, false));
    assert!(speech_present(&b, false));
    assert!(!speech_present(&c, false));
    assert!(speech_present(&[-80, -49], false));
    assert!(!speech_present(&[], false));
    assert_eq!(QUIET_LEVEL, 10);
}
