// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The computer tools' verdicts over hand-built accesses on the person's
//! desktop, at the three levels and in the four flag states.

use harness_core::access::{Access, GrantAnswer, Scope};
use harness_core::kits::kit_spec;
use harness_core::*;
use harness_policy::*;

const LEVELS: [Autonomy; 3] = [Autonomy::Strict, Autonomy::Supervised, Autonomy::Trusted];

fn flag_states() -> [Flags; 4] {
    [(false, false), (true, false), (false, true), (true, true)]
        .map(|(private, untrusted)| Flags { private, untrusted })
}

fn access(kind: ScopeKind, id: &str, reversible: bool) -> Access {
    Access {
        sensitive: false,
        scope: Scope {
            kind,
            id: id.into(),
            label: id.into(),
        },
        preview: Vec::new(),
        reversible,
        remember: Remember::Once,
        confined: false,
        effects: None,
        also: Vec::new(),
        adds: Vec::new(),
    }
}

fn judge(level: Autonomy, tool: &str, flags: &Flags, a: &Access, grant: &GrantAnswer) -> Verdict {
    let p = Policy {
        autonomy: level,
        ..Policy::default()
    };
    let spec = kit_spec(tool).unwrap().tool_spec();
    p.judge(&spec, flags, Some(Resolved { access: a, grant }))
}

// T-CMP-26-1
#[test]
fn screen_act_verdict_table_on_host() {
    // The host answers an action in another app with Ask, never Allow.
    let a = access(ScopeKind::App, "org.example.notes", false);
    for tool in ["screen_act", "screen_steps"] {
        for level in LEVELS {
            for f in flag_states() {
                let rule = match (level, f.private && f.untrusted) {
                    (_, true) => ApprovalRule::ThreeFlag,
                    (Autonomy::Strict, false) => ApprovalRule::Autonomy,
                    _ => ApprovalRule::ExecutesCode,
                };
                let v = judge(level, tool, &f, &a, &GrantAnswer::Ask);
                assert_eq!(v, Verdict::Ask(rule.clone()), "{tool} {level:?} {f:?}");
                assert_eq!(rememberable(&rule, Some(&a)), Remember::Once);
                let off = GrantAnswer::Deny("Turn on control first.".into());
                let v = judge(level, tool, &f, &a, &off);
                assert!(matches!(v, Verdict::Deny(_)), "{tool} {level:?} {f:?}");
            }
        }
    }
}

#[test]
fn read_tools_and_clipboard_write_verdicts() {
    let screen = access(ScopeKind::Screen, "apps", true);
    let reads = [
        "screen_read",
        "screen_apps",
        "screen_wait",
        "screen_look",
        "clipboard_read",
    ];
    for level in LEVELS {
        for f in flag_states() {
            for tool in reads {
                let v = judge(level, tool, &f, &screen, &GrantAnswer::Allow);
                let want = match level {
                    Autonomy::Strict => Verdict::Ask(ApprovalRule::Autonomy),
                    _ => Verdict::Allow,
                };
                assert_eq!(v, want, "{tool} {level:?} {f:?}");
                let off = GrantAnswer::Deny("Turn on screen reading first.".into());
                let v = judge(level, tool, &f, &screen, &off);
                assert!(matches!(v, Verdict::Deny(_)), "{tool} {level:?} {f:?}");
            }
            let v = judge(level, "screen_point", &f, &screen, &GrantAnswer::Allow);
            assert_eq!(v, Verdict::Allow, "screen_point {level:?} {f:?}");
            let clip = access(ScopeKind::App, "clipboard", false);
            let v = judge(level, "clipboard_write", &f, &clip, &GrantAnswer::Ask);
            let rule = match level {
                Autonomy::Strict => ApprovalRule::Autonomy,
                _ => ApprovalRule::Grant,
            };
            assert_eq!(v, Verdict::Ask(rule), "clipboard_write {level:?} {f:?}");
        }
    }
}
