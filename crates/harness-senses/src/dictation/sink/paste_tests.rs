// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn state(injected_at: Option<u64>, receipts: &[u64]) -> PasteState {
    PasteState {
        published_at: 0,
        injected_at,
        receipts: receipts.to_vec(),
        taken: false,
        lazy: true,
    }
}

/// T-DIC-16-1
#[test]
fn paste_wait_finishes_after_quiet_period() {
    let s = state(Some(60), &[100, 180]);
    assert_eq!(paste_wait(&s, 379), PasteStep::Wait);
    let done = PasteStep::Finish {
        read: true,
        restore: true,
    };
    assert_eq!(paste_wait(&s, 380), done);
}

/// T-DIC-16-2
#[test]
fn pre_chord_read_does_not_count() {
    let s = state(Some(60), &[5]);
    assert_eq!(paste_wait(&s, 500), PasteStep::Wait);
    let end = PasteStep::Finish {
        read: false,
        restore: false,
    };
    assert_eq!(paste_wait(&s, 3_000), end);
}

#[test]
fn taken_no_chord_and_blind_waits() {
    let mut s = state(Some(60), &[100]);
    s.taken = true;
    let taken = PasteStep::Finish {
        read: true,
        restore: false,
    };
    assert_eq!(paste_wait(&s, 120), taken);

    let s = state(None, &[]);
    assert_eq!(paste_wait(&s, 499), PasteStep::Wait);
    let give_back = PasteStep::Finish {
        read: false,
        restore: true,
    };
    assert_eq!(paste_wait(&s, 500), give_back);

    let mut s = state(Some(60), &[]);
    s.lazy = false;
    assert_eq!(paste_wait(&s, 559), PasteStep::Wait);
    assert_eq!(paste_wait(&s, 560), give_back);
}
