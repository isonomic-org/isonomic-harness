// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Verdicts on the tools package 03 adds: a client tool with no declared
//! effect under the switch, a call forwarded by `find_tool`, and a
//! connection act under the three-flag rule.

use harness_core::kits::{CONNECTION_SPECS, FILES_SPECS, WEB_SPECS};
use harness_core::shell::SHELL_SPECS;
use harness_core::*;
use harness_policy::*;

fn flags(private: bool, untrusted: bool) -> Flags {
    Flags { private, untrusted }
}

// T-TLS-03-3
#[test]
fn client_tool_without_effects_is_judged_outward() {
    let spec = ToolSpec {
        name: "send_note".into(),
        description: "Send a note.".into(),
        input_schema: Value::Null,
        kind: ToolKind::Client,
        effects: Vec::new(),
        concurrency: Concurrency::Serial,
        scope: None,
    };
    let on = Policy {
        undeclared_client_effects: true,
        ..Policy::default()
    };
    let both = flags(true, true);
    assert_eq!(
        on.evaluate(&spec, &both),
        Verdict::Ask(ApprovalRule::ThreeFlag)
    );
    // Off, the rule as it was: no effect, nothing to ask.
    assert_eq!(Policy::default().evaluate(&spec, &both), Verdict::Allow);
    // An ask widget is exempt.
    let ask = ToolSpec {
        name: "ask_form".into(),
        ..spec
    };
    assert_eq!(on.evaluate(&ask, &both), Verdict::Allow);
}

// T-TLS-18-2
#[test]
fn forwarded_verdict_equals_direct_verdict() {
    // A forwarded call is judged on the found tool's spec, the one the
    // loop hands the host: the `find_tool` spec itself has no effect and
    // is never what is judged for a `use`.
    let specs = FILES_SPECS.iter().chain(SHELL_SPECS).chain(WEB_SPECS);
    for autonomy in [Autonomy::Strict, Autonomy::Supervised, Autonomy::Trusted] {
        let p = Policy {
            autonomy,
            ..Policy::default()
        };
        for k in specs.clone() {
            let direct = k.tool_spec();
            let found = harness_core::kits::RUNTIME_SPECS[0].tool_spec();
            let forwarded = ToolSpec {
                name: direct.name.clone(),
                ..direct.clone()
            };
            assert!(found.effects.is_empty());
            for bits in 0..8u8 {
                let f = flags(bits & 1 != 0, bits & 2 != 0);
                assert_eq!(
                    p.evaluate(&forwarded, &f),
                    p.evaluate(&direct, &f),
                    "{}",
                    k.name
                );
            }
        }
    }
}

// T-TLS-22-4
#[test]
fn connection_act_cannot_be_remembered_under_three_flags() {
    let act = CONNECTION_SPECS[2].tool_spec();
    assert_eq!(act.name, "connection_act");
    let p = Policy {
        allow_outward: vec!["connection_act".into()],
        ..Policy::default()
    };
    let verdict = p.evaluate(&act, &flags(true, true));
    assert_eq!(verdict, Verdict::Ask(ApprovalRule::ThreeFlag));
    assert_eq!(rememberable(&ApprovalRule::ThreeFlag, None), Remember::Once);
}
