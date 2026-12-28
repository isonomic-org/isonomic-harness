// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether memory reaches a session, and when a note is tainted.

use harness_core::*;
use harness_memory::policy::{memory_state, taint, StateInputs};
use harness_memory::Switches;

fn inputs(model: &str) -> StateInputs {
    StateInputs {
        enabled: true,
        session_off: false,
        switches: Switches::default(),
        class: SessionClass::Interactive,
        model: model.into(),
    }
}

#[test]
fn policy_is_off_without_grant() {
    let mut i = inputs("local:small");
    i.switches.granted = false;
    assert_eq!(memory_state(&i), MemoryPolicy::Off);
    assert_eq!(memory_state(&inputs("local:small")), MemoryPolicy::Used);
}

#[test]
fn policy_is_withheld_for_remote_model_without_permission() {
    let mut i = inputs("cloud:large");
    assert_eq!(memory_state(&i), MemoryPolicy::Withheld);
    i.switches.remote_allowed = true;
    assert_eq!(memory_state(&i), MemoryPolicy::Used);
}

#[test]
fn pause_off_and_other_classes_are_off() {
    let mut i = inputs("local:small");
    i.switches.paused = true;
    assert_eq!(memory_state(&i), MemoryPolicy::Off);
    let mut i = inputs("local:small");
    i.session_off = true;
    assert_eq!(memory_state(&i), MemoryPolicy::Off);
    let mut i = inputs("local:small");
    i.enabled = false;
    assert_eq!(memory_state(&i), MemoryPolicy::Off);
}

#[test]
fn agent_note_written_under_untrusted_flag_is_tainted() {
    assert!(taint(&MemoryScope::Agent, true, false));
    assert!(!taint(&MemoryScope::User, true, true));
    assert!(!taint(&MemoryScope::Agent, false, false));
}
