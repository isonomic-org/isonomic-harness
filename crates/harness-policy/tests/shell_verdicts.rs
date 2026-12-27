// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell tools' verdicts over hand-built accesses, at the three levels
//! and in the four flag states.

use harness_core::access::{Access, GrantAnswer, Scope};
use harness_core::shell::SHELL_SPECS;
use harness_core::*;
use harness_policy::*;

const LEVELS: [Autonomy; 3] = [Autonomy::Strict, Autonomy::Supervised, Autonomy::Trusted];

fn spec(name: &str) -> ToolSpec {
    let s = SHELL_SPECS.iter().find(|s| s.name == name).unwrap();
    s.tool_spec()
}

fn flag_states() -> [Flags; 4] {
    [(false, false), (true, false), (false, true), (true, true)]
        .map(|(private, untrusted)| Flags { private, untrusted })
}

fn access(confined: bool, effects: Option<Vec<Effect>>) -> Access {
    Access {
        sensitive: false,
        scope: Scope {
            kind: ScopeKind::Folder,
            id: "f1".into(),
            label: "Design".into(),
        },
        preview: Vec::new(),
        reversible: false,
        remember: Remember::Once,
        confined,
        effects,
        also: Vec::new(),
        adds: Vec::new(),
    }
}

fn judge(level: Autonomy, tool: &str, flags: &Flags, a: &Access, grant: &GrantAnswer) -> Verdict {
    let p = Policy {
        autonomy: level,
        ..Policy::default()
    };
    p.judge(&spec(tool), flags, Some(Resolved { access: a, grant }))
}

// T-SHL-10-4
#[test]
fn process_stop_is_allowed_in_every_flag_state() {
    let a = access(false, None);
    for level in LEVELS {
        for f in flag_states() {
            let v = judge(level, "process_stop", &f, &a, &GrantAnswer::Allow);
            assert_eq!(v, Verdict::Allow, "{level:?} {f:?}");
        }
    }
}

// T-SHL-15-1
#[test]
fn a_host_command_asks_once_only_in_every_flag_state() {
    let a = access(false, None);
    for level in [Autonomy::Supervised, Autonomy::Trusted] {
        for f in flag_states() {
            let v = judge(level, "run_command", &f, &a, &GrantAnswer::Ask);
            let rule = if f.private && f.untrusted {
                ApprovalRule::ThreeFlag
            } else {
                ApprovalRule::ExecutesCode
            };
            assert_eq!(v, Verdict::Ask(rule.clone()), "{level:?} {f:?}");
            assert_eq!(rememberable(&rule, Some(&a)), Remember::Once);
        }
    }
}

// T-SHL-15-2
#[test]
fn a_confined_command_without_network_runs_unasked_with_both_flags() {
    let effects = vec![
        Effect::ExecutesCode,
        Effect::ReadsPrivateData,
        Effect::IngestsUntrustedContent,
        Effect::ModifiesData,
    ];
    let a = access(true, Some(effects));
    let both = Flags {
        private: true,
        untrusted: true,
    };
    let v = judge(
        Autonomy::Supervised,
        "run_command",
        &both,
        &a,
        &GrantAnswer::Allow,
    );
    assert_eq!(v, Verdict::Allow);
}

// T-SHL-20-2
#[test]
fn a_lone_interrupt_asks_like_any_write() {
    // The key is in the input, not the access: a write of ctrl-c and one
    // of enter resolve to the same access, so they get the same verdict.
    let a = access(false, None);
    for f in flag_states() {
        let v = judge(
            Autonomy::Supervised,
            "process_write",
            &f,
            &a,
            &GrantAnswer::Ask,
        );
        let Verdict::Ask(rule) = v else {
            panic!("a write asks: {f:?}")
        };
        assert_eq!(rememberable(&rule, Some(&a)), Remember::Once);
    }
}

// T-SHL-34-1
#[test]
fn an_approved_host_command_is_asked_again() {
    let a = access(false, None);
    let f = Flags::default();
    let first = judge(
        Autonomy::Supervised,
        "run_command",
        &f,
        &a,
        &GrantAnswer::Ask,
    );
    let Verdict::Ask(rule) = first else {
        panic!("a command asks")
    };
    // Nothing is kept: the offer is once, so the same call asks again.
    assert_eq!(rememberable(&rule, Some(&a)), Remember::Once);
    let again = judge(
        Autonomy::Supervised,
        "run_command",
        &f,
        &a,
        &GrantAnswer::Ask,
    );
    assert_eq!(again, Verdict::Ask(rule));
}
