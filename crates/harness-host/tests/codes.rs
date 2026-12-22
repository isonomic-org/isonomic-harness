// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A snapshot of every error code the crates above harness-core define,
//! beside harness-core's own (`harness_core::all_codes`), so a
//! change to a code the model or an app reads shows up in review.
//! `UPDATE_SNAPSHOTS=1 cargo test -p harness-host --test codes` rewrites it.

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/codes.json");

/// The codes of the memory store, the memory policy, the skill tools and
/// the loop, sorted.
fn crate_codes() -> Vec<&'static str> {
    let lists: [&[&str]; 4] = [
        harness_memory::errors::ALL,
        harness_policy::memory::codes::ALL,
        harness_skills::errors::ALL,
        &[
            harness_policy::never_store::CODE,
            harness_loop::ASK_INVALID,
            harness_loop::WIDGET_UNKNOWN,
        ],
    ];
    let mut codes = lists.concat();
    codes.sort_unstable();
    codes
}

// The same snapshot check as harness-core, for the crates above it.
#[test]
fn every_crate_error_code_has_a_snapshot_line() {
    let codes = crate_codes();
    let mut once = codes.clone();
    once.dedup();
    assert_eq!(codes, once, "a code is defined twice");
    let core = harness_core::all_codes();
    for c in &codes {
        assert!(!core.contains(c), "{c} is harness-core's too");
        let (area, name) = c.split_once('.').unwrap_or_default();
        let ok = |s: &str, under: bool| {
            !s.is_empty() && (s.chars()).all(|ch| ch.is_ascii_lowercase() || under && ch == '_')
        };
        assert!(ok(area, false) && ok(name, true), "{c}");
    }
    let mut now = serde_json::to_string_pretty(&codes).unwrap();
    now.push('\n');
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(PATH, &now).unwrap();
    }
    let saved = std::fs::read_to_string(PATH).unwrap_or_default();
    assert!(
        saved == now,
        "codes changed: rerun with UPDATE_SNAPSHOTS=1 and review the diff"
    );
}
