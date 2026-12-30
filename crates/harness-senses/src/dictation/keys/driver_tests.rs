// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::dictation::keys::{KeyEdge, Mode};

fn press(binding: Binding, at_ms: u64) -> KeyFrame {
    KeyFrame::Edge(KeyEdge {
        binding,
        down: true,
        at_ms,
        external: false,
    })
}

// T-DIC-13-1
#[test]
fn long_capture_cancel_asks_first() {
    let mut c = CancelConfirm::new(0);
    assert!(c.press(4_900));
    let mut c = CancelConfirm::new(0);
    assert!(!c.press(5_000));
    assert!(c.press(8_000));
    let mut c = CancelConfirm::new(0);
    assert!(!c.press(5_000));
    assert!(!c.press(8_100));
    // Through the driver: the first press asks, the second cancels.
    let settings = KeySettings {
        mode: Mode::Toggle,
        ..KeySettings::default()
    };
    let mut d = KeyDriver::new(settings);
    assert!(matches!(
        d.frame(press(Binding::Dictate, 0))[..],
        [KeyEffect::Start { .. }]
    ));
    d.listening(100);
    assert_eq!(
        d.frame(press(Binding::Cancel, 9_000)),
        [KeyEffect::Notice("confirm_cancel")]
    );
    let done = d.frame(press(Binding::Cancel, 10_000));
    assert_eq!(
        done,
        [KeyEffect::Cancel {
            binding: Binding::Dictate
        }]
    );
    // Another capture holds the microphone: a start press says so.
    d.microphone_held(true);
    assert_eq!(
        d.frame(press(Binding::Dictate, 20_000)),
        [KeyEffect::Notice("busy")]
    );
}
