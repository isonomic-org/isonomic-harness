// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The verdicts of the `media` and `documents` tools, `notify`, and the
//! connection tools under the flags.

use super::*;
use crate::unattended::in_plan_mode;
use harness_core::access::Scope;
use harness_core::kits::{kit_spec, CONNECTION_SPECS};

fn policy(autonomy: Autonomy) -> Policy {
    Policy {
        autonomy,
        allow_outward: Vec::new(),
        undeclared_client_effects: false,
    }
}

fn folder(reversible: bool) -> Access {
    Access {
        sensitive: false,
        scope: Scope {
            kind: ScopeKind::Folder,
            id: "f1".into(),
            label: "Design".into(),
        },
        preview: vec![],
        reversible,
        remember: Remember::Always,
        confined: false,
        effects: None,
        also: Vec::new(),
        adds: Vec::new(),
    }
}

fn spec(name: &str) -> ToolSpec {
    match kit_spec(name) {
        Some(k) => k.tool_spec(),
        None => CONNECTION_SPECS
            .iter()
            .find(|p| p.name == name)
            .map(|p| p.tool_spec())
            .unwrap(),
    }
}

const NONE: Flags = Flags {
    private: false,
    untrusted: false,
};
const BOTH: Flags = Flags {
    private: true,
    untrusted: true,
};

// T-KIT-03-3
#[test]
fn image_read_sets_both_flags() {
    let s = spec("image_read");
    let a = folder(true);
    let r = Resolved {
        access: &a,
        grant: &GrantAnswer::Allow,
    };
    let v = policy(Autonomy::Supervised).judge(&s, &NONE, Some(r));
    assert_eq!(v, Verdict::Allow);
    let mut flags = NONE;
    flags.note(&s.effects);
    assert_eq!(flags, BOTH);
    let strict = policy(Autonomy::Strict).judge(&s, &NONE, Some(r));
    assert_eq!(strict, Verdict::Ask(ApprovalRule::Autonomy));
}

// T-KIT-09-4
#[test]
fn present_is_not_outward_under_three_flags() {
    let a = folder(true);
    let r = Resolved {
        access: &a,
        grant: &GrantAnswer::Allow,
    };
    for level in [Autonomy::Supervised, Autonomy::Trusted] {
        let v = policy(level).judge(&spec("present_files"), &BOTH, Some(r));
        assert_eq!(v, Verdict::Allow);
    }
}

// T-KIT-11-4: the write grant is held "ask first" (no grant answers
// allow); with no write grant at all the grant check denies.
#[test]
fn convert_asks_without_a_write_grant() {
    let a = folder(true);
    let asks = Resolved {
        access: &a,
        grant: &GrantAnswer::Ask,
    };
    let s = spec("doc_convert");
    let v = policy(Autonomy::Supervised).judge(&s, &NONE, Some(asks));
    assert_eq!(v, Verdict::Ask(ApprovalRule::Grant));
    assert_eq!(
        (a.scope.kind.clone(), a.scope.label.as_str()),
        (ScopeKind::Folder, "Design")
    );
    let allows = Resolved {
        access: &a,
        grant: &GrantAnswer::Allow,
    };
    assert_eq!(
        policy(Autonomy::Trusted).judge(&s, &BOTH, Some(allows)),
        Verdict::Allow
    );
}

/// `artifact_write` and `notify` have no effects: allowed at every level
/// and under any flags, refused in plan mode.
#[test]
fn quiet_changes_run_unasked_but_not_in_plan_mode() {
    let notify = ToolSpec {
        name: "notify".into(),
        description: String::new(),
        input_schema: Value::Null,
        kind: ToolKind::Engine,
        effects: Vec::new(),
        concurrency: Concurrency::Serial,
        scope: None,
    };
    for s in [spec("artifact_write"), notify] {
        for level in [Autonomy::Strict, Autonomy::Supervised, Autonomy::Trusted] {
            for flags in [NONE, BOTH] {
                assert_eq!(policy(level).judge(&s, &flags, None), Verdict::Allow);
            }
        }
        assert!(
            matches!(in_plan_mode(&s, None), Some(Verdict::Deny(_))),
            "{}",
            s.name
        );
    }
    assert_eq!(in_plan_mode(&spec("image_read"), None), None);
}

// T-KIT-21-4
#[test]
fn listing_sets_the_untrusted_flag() {
    let mut flags = NONE;
    flags.note(&spec("connections").effects);
    assert_eq!(flags, BOTH);
}

// T-KIT-22-2
#[test]
fn send_is_never_remembered_under_three_flags() {
    let v = policy(Autonomy::Trusted).judge(&spec("connection_act"), &BOTH, None);
    assert_eq!(v, Verdict::Ask(ApprovalRule::ThreeFlag));
    assert_eq!(rememberable(&ApprovalRule::ThreeFlag, None), Remember::Once);
}
