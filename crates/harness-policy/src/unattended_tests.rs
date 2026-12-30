// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The class rule and the plan mode rule over every built-in kit tool, at
//! each autonomy level and flag state (AGT-05, AGT-17).

use super::*;
use crate::{Autonomy, Flags, Policy};
use harness_core::kits::agents::AGENTS_SPECS;
use harness_core::kits::memory::MEMORY_SPECS;
use harness_core::kits::{
    BROWSER_SPECS, COMPUTER_SPECS, CONNECTION_SPECS, FILES_SPECS, RUNTIME_SPECS, WEB_SPECS,
};
use harness_core::shell::SHELL_SPECS;
use harness_core::{Effect, ScopeKind};

const LEVELS: [Autonomy; 3] = [Autonomy::Strict, Autonomy::Supervised, Autonomy::Trusted];

/// Every tool spec of every built-in kit.
fn every_kit_tool() -> Vec<ToolSpec> {
    let kits = FILES_SPECS.iter().chain(WEB_SPECS).chain(BROWSER_SPECS);
    let kits = kits
        .chain(SHELL_SPECS)
        .chain(MEMORY_SPECS)
        .chain(AGENTS_SPECS);
    let mut specs: Vec<ToolSpec> = kits.map(|k| k.tool_spec()).collect();
    specs.extend(COMPUTER_SPECS.iter().map(|k| k.tool_spec()));
    specs.extend(RUNTIME_SPECS.iter().map(|p| p.tool_spec()));
    specs.extend(CONNECTION_SPECS.iter().map(|p| p.tool_spec()));
    specs
}

fn every_flag_state() -> [Flags; 4] {
    let f = |private, untrusted| Flags { private, untrusted };
    [
        f(false, false),
        f(true, false),
        f(false, true),
        f(true, true),
    ]
}

fn policy(autonomy: Autonomy) -> Policy {
    Policy {
        autonomy,
        ..Policy::default()
    }
}

// T-AGT-05-1
#[test]
fn delegated_sessions_never_get_ask() {
    for level in LEVELS {
        for flags in every_flag_state() {
            for spec in every_kit_tool() {
                let usual = policy(level).judge(&spec, &flags, None);
                let helper = for_class(&SessionClass::Delegated, usual.clone());
                match usual {
                    Verdict::Ask(_) => {
                        assert_eq!(helper, Verdict::Deny(NEEDS_PERSON.into()), "{}", spec.name);
                    }
                    other => assert_eq!(helper, other, "{}", spec.name),
                }
                assert!(!matches!(helper, Verdict::Ask(_)));
            }
        }
    }
    assert_eq!(denial_code(NEEDS_PERSON), Some("delegate.needs_person"));
}

#[test]
fn other_classes_keep_the_unattended_rule() {
    let ask = || Verdict::Ask(harness_core::ApprovalRule::ActsOutward);
    assert_eq!(for_class(&SessionClass::Interactive, ask()), ask());
    let auto = for_class(&SessionClass::Autonomous, ask());
    assert_eq!(auto, Verdict::Deny(NO_ONE_TEXT.into()));
    assert_eq!(denial_code(NO_ONE_TEXT), None);
}

// T-AGT-17-1
#[test]
fn plan_mode_denies_every_changing_effect() {
    let changes = |s: &ToolSpec| {
        s.effects.iter().any(|e| match e {
            Effect::ModifiesData | Effect::ExecutesCode => true,
            // Fetching an address is a read.
            Effect::ActsOutward => s.scope != Some(ScopeKind::Web),
            _ => false,
        })
    };
    for level in LEVELS {
        for flags in every_flag_state() {
            for spec in every_kit_tool() {
                let rule = in_plan_mode(&spec, None);
                if changes(&spec) {
                    assert_eq!(
                        rule,
                        Some(Verdict::Deny(PLAN_READ_ONLY.into())),
                        "{}",
                        spec.name
                    );
                } else {
                    assert_eq!(rule, None, "{}", spec.name);
                    let usual = policy(level).judge(&spec, &flags, None);
                    assert!(matches!(
                        usual,
                        Verdict::Allow | Verdict::Ask(_) | Verdict::Deny(_)
                    ));
                }
            }
        }
    }
    assert_eq!(denial_code(PLAN_READ_ONLY), Some("plan.read_only"));
}
