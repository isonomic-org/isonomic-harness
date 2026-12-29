// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The permission rules under the names of the test register: words,
//! expiry, what is remembered, who decides, and the three-flag rule under
//! every policy.

use harness_core::access::{Access, Scope};
use harness_core::*;
use harness_policy::*;
use harness_testkit::gen::Lcg;

fn spec(name: &str, effects: &[Effect]) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: String::new(),
        input_schema: Value::Object(Default::default()),
        kind: ToolKind::Engine,
        effects: effects.to_vec(),
        concurrency: Concurrency::Parallel,
        scope: None,
    }
}

fn request(id: &str, expires_at: Option<Millis>) -> ApprovalRequest {
    ApprovalRequest {
        approval: ApprovalId::from(id),
        call: None,
        summary: "send".into(),
        rule: ApprovalRule::ActsOutward,
        effects: vec![Effect::ActsOutward],
        expires_at,
        scope: None,
        preview: Vec::new(),
        reversible: None,
        remember: None,
        confirm: None,
        calls: Vec::new(),
    }
}

// T-PRM-07-1
#[test]
fn ambiguous_words_deny() {
    let raw = "sure, why not";
    let got = interpret(&DecisionInput::Text(raw.into()));
    assert_eq!(got, (Decision::Deny, Basis::Ambiguous, Some(raw.into())));
}

// T-PRM-08-1
#[test]
fn expired_takes_only_due_approvals() {
    let mut book = Approvals::new();
    for (id, at) in [("a1", 1_000), ("a2", 2_000)] {
        book.add(PendingApproval {
            session: SessionId::from("s1"),
            owner: AppId::from("chat"),
            request: request(id, Some(at)),
            requested_at: 0,
        });
    }
    let due = book.expired(1_500);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].request.approval, ApprovalId::from("a1"));
    let left = book.list(None);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].request.approval, ApprovalId::from("a2"));
}

// T-PRM-09-1
#[test]
fn screen_action_is_remembered_once_only() {
    let access = Access {
        sensitive: false,
        scope: Scope {
            kind: ScopeKind::App,
            id: "com.example.editor".into(),
            label: "Editor".into(),
        },
        preview: Vec::new(),
        reversible: false,
        remember: Remember::Always,
        confined: false,
        effects: None,
        also: Vec::new(),
        adds: Vec::new(),
    };
    for rule in [ApprovalRule::ExecutesCode, ApprovalRule::ActsOutward] {
        assert_eq!(rememberable(&rule, Some(&access)), Remember::Once);
    }
    let undoable = Access {
        sensitive: false,
        reversible: true,
        ..access
    };
    let got = rememberable(&ApprovalRule::ActsOutward, Some(&undoable));
    assert_eq!(got, Remember::Once);
}

// T-PRM-36-1
#[test]
fn no_model_decider_exists() {
    let known = [DeciderScope::Shell, DeciderScope::App, DeciderScope::Host];
    let names: Vec<String> = known
        .iter()
        .map(|d| serde_json::to_string(d).unwrap())
        .collect();
    assert_eq!(names, [r#""shell""#, r#""app""#, r#""host""#]);
    for word in ["model", "assistant", "agent"] {
        let read: DeciderScope = serde_json::from_str(&format!("\"{word}\"")).unwrap();
        assert_eq!(read, DeciderScope::Other(word.into()), "{word}");
    }
    // The only deciders a caller can be: the shell and an app; the host
    // decides only timeouts and cancels, never through may_decide.
    let token = UserActionToken("t".into());
    let owner = AppId::from("chat");
    assert!(may_decide(&Caller::Shell, &owner, Some(&token), true).is_ok());
    assert!(may_decide(&Caller::first_party("chat"), &owner, Some(&token), true).is_ok());
    for kind in [AppKind::View, AppKind::ThirdParty] {
        let app = Caller::App {
            app: owner.clone(),
            kind,
        };
        assert!(may_decide(&app, &owner, Some(&token), true).is_err());
    }
}

// T-PRM-38-1
#[test]
fn three_flag_asks_under_every_policy() {
    let both = Flags {
        private: true,
        untrusted: true,
    };
    let levels = [Autonomy::Strict, Autonomy::Supervised, Autonomy::Trusted];
    let all = [
        Effect::ReadsPrivateData,
        Effect::IngestsUntrustedContent,
        Effect::ExecutesCode,
        Effect::ModifiesData,
    ];
    let mut rng = Lcg(0x38_0001);
    for _ in 0..2_000 {
        let mut effects = vec![Effect::ActsOutward];
        effects.extend(all.iter().filter(|_| rng.chance(50)).cloned());
        let mut tool = spec("send_email", &effects);
        if rng.chance(30) {
            tool.kind = ToolKind::Client;
        }
        let policy = Policy {
            autonomy: levels[rng.below(3) as usize],
            allow_outward: match rng.chance(50) {
                true => vec!["send_email".to_owned()],
                false => Vec::new(),
            },
            undeclared_client_effects: rng.chance(50),
        };
        let got = policy.evaluate(&tool, &both);
        assert!(
            matches!(
                got,
                Verdict::Ask(ApprovalRule::ThreeFlag) | Verdict::Deny(_)
            ),
            "{got:?} for {policy:?}"
        );
    }
}
