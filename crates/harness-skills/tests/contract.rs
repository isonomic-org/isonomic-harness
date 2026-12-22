// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fake skill store passes the skills contract; the engine's store
//! runs the same suite.

use harness_skills::store::contract;
use harness_skills::MemorySkills;

#[test]
fn the_fake_store_passes_the_contract() {
    contract::run(MemorySkills::new);
}

#[test]
fn the_fake_store_runs_every_case() {
    let t = contract::tally(MemorySkills::new);
    assert_eq!(t.ran, contract::CASES);
    assert!(t.skipped.is_empty());
    harness_core::contract::check_tally(&t, contract::CASES, &[]).unwrap();
}
