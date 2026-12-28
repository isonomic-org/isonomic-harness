// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A helper's limits cut from its parent's (AGT-06).

use harness_policy::{child_limits, ChildRule, Limits};

fn limits(tokens: u64, steps: u64, wall_ms: u64) -> Limits {
    Limits {
        tokens: Some(tokens),
        steps: Some(steps),
        wall_ms: Some(wall_ms),
        cost_micros: None,
    }
}

// T-AGT-06-1
#[test]
fn child_limits_are_the_smaller_of_share_and_what_is_left() {
    let parent = limits(40_000, 40, 3_600_000);
    let left = limits(6_000, 30, 3_000_000);
    let rule = ChildRule {
        share_percent: 25,
        steps: 30,
        wall_ms: 600_000,
    };
    assert_eq!(
        child_limits(&parent, &left, &rule),
        limits(6_000, 10, 600_000)
    );
}

// T-AGT-06-2
#[test]
fn intel_profile_gets_a_longer_wall_limit() {
    let parent = limits(40_000, 40, 7_200_000);
    let rule = ChildRule {
        share_percent: 25,
        steps: 30,
        wall_ms: 1_800_000,
    };
    assert_eq!(
        child_limits(&parent, &parent, &rule),
        limits(10_000, 10, 1_800_000)
    );
}

#[test]
fn a_parent_without_limits_gives_the_rule() {
    let none = Limits::default();
    let rule = ChildRule {
        share_percent: 25,
        steps: 30,
        wall_ms: 600_000,
    };
    let got = child_limits(&none, &none, &rule);
    assert_eq!(
        (got.tokens, got.steps, got.wall_ms),
        (None, Some(30), Some(600_000))
    );
    let tight = limits(40_000, 40, 3_600_000);
    let left = limits(10, 0, 5);
    let got = child_limits(&tight, &left, &rule);
    assert_eq!(
        got,
        limits(10, 1, 5),
        "never looser than what is left, one step at least"
    );
}
