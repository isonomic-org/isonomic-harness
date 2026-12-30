// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The delegation check (AGT-01): depth from the log, the limit clamped
//! to four, and a narrowed delegation always passing.

use harness_core::*;
use harness_loop::*;
use harness_policy::Limits;
use harness_testkit::gen::Lcg;

fn limits(tokens: u64, steps: u64) -> Limits {
    Limits {
        tokens: Some(tokens),
        steps: Some(steps),
        wall_ms: Some(600_000),
        cost_micros: None,
    }
}

fn delegation(depth: u32, tools: &[&str], limits: Limits) -> Delegation {
    Delegation {
        parent: ParentRef {
            session: SessionId::from("ses_0001"),
            call: CallId::from("cal_0001"),
        },
        task: "Find the notes.".into(),
        depth,
        tools: tools.iter().map(|t| t.to_string()).collect(),
        limits,
    }
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|t| t.to_string()).collect()
}

// T-AGT-01-1
#[test]
fn delegation_deeper_than_limit_is_refused() {
    let parent = limits(40_000, 40);
    let d = delegation(2, &["read_file"], parent);
    let got = check_delegation(&d, 1, &names(&["read_file", "todo"]), &parent);
    assert_eq!(got, Err(DelegationError::TooDeep { max: 1 }));
    assert_eq!(code_of(&got.unwrap_err()), "delegate.too_deep");
    assert_eq!(code_of(&DelegationError::WidensLimits), "delegate.failed");
}

// T-AGT-01-2
#[test]
fn depth_limit_is_clamped_to_four() {
    let parent = limits(40_000, 40);
    let tools = names(&["read_file"]);
    assert_eq!(depth_limit(9), 4);
    let four = delegation(4, &["read_file"], parent);
    assert_eq!(check_delegation(&four, 9, &tools, &parent), Ok(()));
    let five = delegation(5, &["read_file"], parent);
    assert_eq!(
        check_delegation(&five, 9, &tools, &parent),
        Err(DelegationError::TooDeep { max: 4 })
    );
}

// T-AGT-01-3
#[test]
fn narrowed_delegations_always_pass() {
    let parent_tools: Vec<String> = (0..12).map(|i| format!("tool_{i}")).collect();
    let parent = limits(40_000, 40);
    let mut rng = Lcg(9);
    for _ in 0..500 {
        let tools: Vec<&str> = parent_tools
            .iter()
            .filter(|_| rng.chance(50))
            .map(String::as_str)
            .collect();
        let x = Limits {
            tokens: rng.chance(70).then(|| u64::from(rng.below(80_000))),
            steps: rng.chance(70).then(|| u64::from(rng.below(80))),
            wall_ms: rng.chance(70).then(|| u64::from(rng.below(2_000_000))),
            cost_micros: rng.chance(30).then(|| u64::from(rng.below(1_000))),
        };
        let d = delegation(1, &tools, parent.tighten(&x));
        assert_eq!(check_delegation(&d, 1, &parent_tools, &parent), Ok(()));
        let wider: Vec<&str> = tools.iter().copied().chain(["outside"]).collect();
        let d = delegation(1, &wider, parent.tighten(&x));
        assert_eq!(
            check_delegation(&d, 1, &parent_tools, &parent),
            Err(DelegationError::WidensTools("outside".into()))
        );
    }
}

#[test]
fn depth_comes_from_the_log() {
    assert_eq!(depth_of(&[]), 0);
}
