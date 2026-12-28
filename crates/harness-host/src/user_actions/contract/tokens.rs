// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The token rules on top of [`super::run`]: a token for an approval is
//! bound to what its card showed, every token is good only for its
//! lifetime, a capture's sources are compared as a set, and a wrong guess
//! does not spend the person's press.

use super::*;
use harness_policy::token::approval_digest;

/// A [`Bench`] whose clock the suite moves.
pub trait TokenBench: Bench {
    /// Let `ms` pass on the resolver's clock.
    fn advance(&self, ms: u64);
}

/// The cases of [`run_tokens`], in order.
pub const TOKEN_CASES: &[&str] = &[
    "approval_token_verifies_once",
    "approval_token_for_other_input_fails",
    "a_token_for_another_session_fails",
    "a_token_from_another_caller_fails",
    "a_token_for_another_approval_fails",
    "an_approval_token_expires_after_120_seconds",
    "capture_token_sources_must_be_equal_as_a_set",
    "capture_token_expires_after_ten_seconds",
    "a_capture_token_does_not_decide_an_approval",
    "a_rewind_token_is_for_one_turn",
    "a_wrong_guess_does_not_spend_the_token",
    "an_unknown_token_fails",
];

/// Run every case on fresh benches; panics on the first broken rule with
/// its case's name first. Returns how many cases ran.
pub fn run_tokens<B: TokenBench>(make: impl Fn() -> B) -> usize {
    let mut t = Tally::new();
    for (n, name) in TOKEN_CASES.iter().enumerate() {
        t.case(name, || case(&make(), n));
    }
    check_tally(&t, TOKEN_CASES.len(), &[]).unwrap_or_else(|e| panic!("token contract: {e}"));
    TOKEN_CASES.len()
}

/// Approval `a` of a run_command call with `command`, as shown.
pub fn shown(a: &str, command: &str) -> Target {
    let request = ApprovalRequest {
        approval: ApprovalId::from(a),
        call: Some(CallId::from("call_1")),
        summary: "run_command".into(),
        rule: ApprovalRule::ExecutesCode,
        effects: vec![Effect::ExecutesCode],
        expires_at: None,
        scope: None,
        preview: Vec::new(),
        reversible: None,
        remember: None,
        confirm: None,
        calls: Vec::new(),
    };
    let input = Value::object([("command", Value::from(command))]);
    Target::Shown {
        approval: request.approval.clone(),
        digest: approval_digest(&request, "run_command", &input),
    }
}

fn capture(kind: CaptureKind, sources: &[CaptureSource]) -> Target {
    Target::Capture {
        kind,
        sources: sources.to_vec(),
    }
}

fn case<B: TokenBench>(b: &B, n: usize) {
    use CaptureSource::{Mic, System};
    let shell = Caller::shell();
    let (s1, s2) = (SessionId::from("s1"), SessionId::from("s2"));
    let owner = AppId::from("chat");
    let a1 = shown("a1", "ls");
    // An approval is looked up as pending by its id; a capture or a
    // rewind is open while the session is.
    let open = |s: &SessionId, x: &Target| {
        let pending = match x {
            Target::Shown { approval, .. } => Target::Approval(approval.clone()),
            other => other.clone(),
        };
        b.open(s, &pending, &owner);
    };
    let check = |t: &UserActionToken, s: &SessionId, x: &Target| b.verify_action(&shell, t, s, x);
    match n {
        0 => {
            open(&s1, &a1);
            let t = b.mint(&shell, &s1, &a1);
            b.advance(1_000);
            assert!(check(&t, &s1, &a1), "the first use");
            assert!(!check(&t, &s1, &a1), "spent by the first use");
        }
        1 => {
            open(&s1, &a1);
            let t = b.mint(&shell, &s1, &a1);
            assert!(!check(&t, &s1, &shown("a1", "rm -r .")));
        }
        2 => {
            open(&s1, &a1);
            open(&s2, &a1);
            let t = b.mint(&shell, &s1, &a1);
            assert!(!check(&t, &s2, &a1));
        }
        3 => {
            open(&s1, &a1);
            let t = b.mint(&Caller::app("chat", AppKind::FirstParty), &s1, &a1);
            assert!(!check(&t, &s1, &a1));
        }
        4 => {
            let a2 = shown("a2", "ls");
            open(&s1, &a1);
            open(&s1, &a2);
            let t = b.mint(&shell, &s1, &a1);
            assert!(!check(&t, &s1, &a2));
        }
        5 => {
            open(&s1, &a1);
            let young = b.mint(&shell, &s1, &a1);
            b.advance(APPROVAL_TOKEN_MS - 1);
            assert!(check(&young, &s1, &a1), "good inside its lifetime");
            let old = b.mint(&shell, &s1, &a1);
            b.advance(APPROVAL_TOKEN_MS);
            assert!(!check(&old, &s1, &a1), "void after 120 seconds");
        }
        6 => {
            let asked = capture(CaptureKind::Meeting, &[Mic]);
            let wider = capture(CaptureKind::Meeting, &[Mic, System]);
            open(&s1, &asked);
            open(&s1, &wider);
            let t = b.mint(&shell, &s1, &asked);
            b.advance(1_000);
            assert!(!check(&t, &s1, &wider), "a wider capture");
            assert!(check(&t, &s1, &asked));
            let both = b.mint(&shell, &s1, &wider);
            assert!(!check(&both, &s1, &asked), "a narrower capture");
            let turned = capture(CaptureKind::Meeting, &[System, Mic, Mic]);
            assert!(check(&both, &s1, &turned), "order and repeats are ignored");
        }
        7 => {
            let x = capture(CaptureKind::Dictation, &[Mic]);
            open(&s1, &x);
            let t = b.mint(&shell, &s1, &x);
            b.advance(CAPTURE_TOKEN_MS + 1);
            assert!(!check(&t, &s1, &x));
        }
        8 => {
            let x = capture(CaptureKind::Dictation, &[Mic]);
            open(&s1, &x);
            open(&s1, &a1);
            let t = b.mint(&shell, &s1, &x);
            assert!(!check(&t, &s1, &a1));
            assert!(!check(&t, &s1, &Target::Approval(ApprovalId::from("a1"))));
        }
        9 => {
            let rewind = |turn: &str| Target::Rewind {
                before: TurnId::from(turn),
                what: RewindWhat::Both,
            };
            open(&s1, &rewind("t1"));
            open(&s1, &rewind("t2"));
            let t = b.mint(&shell, &s1, &rewind("t1"));
            assert!(!check(&t, &s1, &rewind("t2")));
            assert!(check(&t, &s1, &rewind("t1")));
        }
        10 => {
            open(&s1, &a1);
            let t = b.mint(&shell, &s1, &a1);
            assert!(!check(&t, &s1, &shown("a1", "rm -r .")));
            assert!(!check(&t, &s2, &a1));
            assert!(check(&t, &s1, &a1), "the person's press is still good");
        }
        _ => {
            open(&s1, &a1);
            let made = UserActionToken("ua-1-0000000000000000".into());
            assert!(!check(&made, &s1, &a1));
        }
    }
}
