// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The user-action contract: what every [`ScopeResolver`] must do with
//! user-action tokens, for approvals and for questions alike.
//! [`crate::MemoryScopes`] passes it here; an engine's resolver runs the
//! same suite through a [`Bench`].

use super::*;
use harness_core::contract::{check_tally, Tally};

/// What the suite needs beside the resolver: a way to make approvals
/// pending and questions open and end them, and to mint the token the
/// window would.
pub trait Bench: ScopeResolver {
    /// `target` of `session`, a session `owner` owns, is now pending
    /// (a new request each time).
    fn open(&self, session: &SessionId, target: &Target, owner: &AppId);
    /// `target` of `session` is no longer pending without a use of a
    /// token: decided or answered by someone else, timed out, its turn
    /// cancelled or its session purged.
    fn close(&self, session: &SessionId, target: &Target);
    /// The token the window mints when `caller` acts on `target`.
    fn mint(&self, caller: &Caller, session: &SessionId, target: &Target) -> UserActionToken;
}

mod tokens;
pub use tokens::{run_tokens, TokenBench, TOKEN_CASES};

/// The check the host makes for `target`.
fn verify<B: Bench>(b: &B, c: &Caller, t: &UserActionToken, s: &SessionId, x: &Target) -> bool {
    match x {
        Target::Approval(a) => b.verify_user_action(c, t, s, a),
        Target::Question(q) => b.verify_answer_action(c, t, s, q),
        other => b.verify_action(c, t, s, other),
    }
}

fn result(n: &str) -> Target {
    Target::Result(CallId::from(n))
}

fn action(n: &str) -> Target {
    Target::Action(CallId::from(n))
}

fn approval(n: &str) -> Target {
    Target::Approval(ApprovalId::from(n))
}

fn question(n: &str) -> Target {
    Target::Question(QuestionId::from(n))
}

/// A capture has no id: another one listens to something else.
fn capture(n: &str) -> Target {
    let source = match n {
        "x-1" => CaptureSource::Mic,
        _ => CaptureSource::System,
    };
    Target::Capture {
        kind: CaptureKind::Dictation,
        sources: vec![source],
    }
}

/// The number of cases [`tally`] runs: five for each kind of target,
/// two across kinds, and one for what a capture asks for.
pub const CASES: usize = 28;

/// Run every check against fresh benches from `make`; panics on the first
/// failure, with its case's name first, and when a case did not run.
pub fn run<B: Bench>(make: impl Fn() -> B) {
    let t = tally(make);
    check_tally(&t, CASES, &[]).unwrap_or_else(|e| panic!("user-action contract: {e}"));
}

/// Run the five checks of each kind as cases named `<check> for <kind>`.
macro_rules! by_kind {
    ($t:ident, $make:ident, $($kind:ident),*) => {$(
        $t.case(concat!("nothing_for_what_is_not_pending for ", stringify!($kind)), || {
            nothing_for_what_is_not_pending(&$make(), $kind)
        });
        $t.case(concat!("only_its_decider_session_and_target for ", stringify!($kind)), || {
            only_its_decider_session_and_target(&$make(), $kind)
        });
        $t.case(concat!("spent_by_one_use for ", stringify!($kind)), || {
            spent_by_one_use(&$make(), $kind)
        });
        $t.case(concat!("void_once_no_longer_pending for ", stringify!($kind)), || {
            void_once_no_longer_pending(&$make(), $kind)
        });
        $t.case(concat!("built_from_the_ids_decides_nothing for ", stringify!($kind)), || {
            built_from_the_ids_decides_nothing(&$make(), $kind)
        });
    )*};
}

/// Every check against fresh benches from `make`, counted; panics on the
/// first failure, with its case's name first.
pub fn tally<B: Bench>(make: impl Fn() -> B) -> Tally {
    let mut t = Tally::new();
    by_kind!(t, make, approval, question, result, action, capture);
    t.case("approvals_and_questions_do_not_mix", || {
        approvals_and_questions_do_not_mix(&make())
    });
    t.case("no_two_kinds_mix", || no_two_kinds_mix(&make()));
    t.case("a_capture_is_only_what_was_asked_for", || {
        a_capture_is_only_what_was_asked_for(&make())
    });
    t
}

/// A token for a capture is for one kind and exactly its sources.
fn a_capture_is_only_what_was_asked_for<B: Bench>(b: &B) {
    use CaptureSource::{Mic, System};
    let (shell, s) = (Caller::shell(), SessionId::from("s-1"));
    let of = |kind: CaptureKind, sources: &[CaptureSource]| Target::Capture {
        kind,
        sources: sources.to_vec(),
    };
    let asked = of(CaptureKind::Meeting, &[Mic]);
    let others = [
        of(CaptureKind::Dictation, &[Mic]),
        of(CaptureKind::VoiceInput, &[Mic]),
        of(CaptureKind::Meeting, &[Mic, System]),
        of(CaptureKind::Meeting, &[]),
    ];
    for x in others.iter().chain([&asked]) {
        b.open(&s, x, &AppId::from("chat"));
    }
    let t = b.mint(&shell, &s, &asked);
    for x in &others {
        assert!(!verify(b, &shell, &t, &s, x), "{asked:?} starts {x:?}");
    }
    assert!(verify(b, &shell, &t, &s, &asked));
}

/// A token for one kind of target never acts on another kind with
/// the same id.
fn no_two_kinds_mix<B: Bench>(b: &B) {
    let shell = Caller::shell();
    let s = SessionId::from("s-1");
    let kinds = [
        approval("x-1"),
        question("x-1"),
        result("x-1"),
        action("x-1"),
        capture("x-1"),
    ];
    for x in &kinds {
        b.open(&s, x, &AppId::from("chat"));
    }
    for x in &kinds {
        let t = b.mint(&shell, &s, x);
        for y in kinds.iter().filter(|y| *y != x) {
            assert!(!verify(b, &shell, &t, &s, y), "{x:?} acts on {y:?}");
        }
        assert!(verify(b, &shell, &t, &s, x));
    }
}

fn nothing_for_what_is_not_pending<B: Bench>(b: &B, kind: fn(&str) -> Target) {
    let shell = Caller::shell();
    let chat = Caller::app("chat", AppKind::FirstParty);
    let (s, x) = (SessionId::from("s-1"), kind("x-1"));
    let early = b.mint(&shell, &s, &x);
    b.open(&s, &x, &AppId::from("chat"));
    assert!(
        !verify(b, &shell, &early, &s, &x),
        "a token minted before {x:?} was pending decides nothing"
    );
    // Another app's session, a View and third-party code get nothing.
    for c in [
        Caller::app("docs", AppKind::FirstParty),
        Caller::app("chat", AppKind::View),
        Caller::app("chat", AppKind::ThirdParty),
    ] {
        let t = b.mint(&c, &s, &x);
        assert!(!verify(b, &c, &t, &s, &x), "{c:?} may not decide");
    }
    // A session a third-party app owns is the shell's to decide.
    let (s2, x2) = (SessionId::from("s-2"), kind("x-2"));
    b.open(&s2, &x2, &AppId::from("widget"));
    let w = Caller::app("widget", AppKind::ThirdParty);
    let t = b.mint(&w, &s2, &x2);
    assert!(!verify(b, &w, &t, &s2, &x2));
    let t = b.mint(&shell, &s2, &x2);
    assert!(verify(b, &shell, &t, &s2, &x2));
    let t = b.mint(&chat, &s, &x);
    assert!(verify(b, &chat, &t, &s, &x));
}

fn only_its_decider_session_and_target<B: Bench>(b: &B, kind: fn(&str) -> Target) {
    let shell = Caller::shell();
    let chat = Caller::app("chat", AppKind::FirstParty);
    let owner = AppId::from("chat");
    let (s, s2) = (SessionId::from("s-1"), SessionId::from("s-2"));
    let (x, x2) = (kind("x-1"), kind("x-2"));
    b.open(&s, &x, &owner);
    b.open(&s2, &x, &owner);
    b.open(&s, &x2, &owner);
    let t = b.mint(&shell, &s, &x);
    assert!(!verify(b, &chat, &t, &s, &x), "another decider");
    assert!(!verify(b, &shell, &t, &s2, &x), "another session");
    assert!(!verify(b, &shell, &t, &s, &x2), "another id");
    assert!(verify(b, &shell, &t, &s, &x), "its own");
}

fn spent_by_one_use<B: Bench>(b: &B, kind: fn(&str) -> Target) {
    let shell = Caller::shell();
    let (s, x) = (SessionId::from("s-1"), kind("x-1"));
    b.open(&s, &x, &AppId::from("chat"));
    let t = b.mint(&shell, &s, &x);
    assert!(verify(b, &shell, &t, &s, &x));
    assert!(!verify(b, &shell, &t, &s, &x), "spent");
}

fn void_once_no_longer_pending<B: Bench>(b: &B, kind: fn(&str) -> Target) {
    let shell = Caller::shell();
    let (s, x) = (SessionId::from("s-1"), kind("x-1"));
    b.open(&s, &x, &AppId::from("chat"));
    let first = b.mint(&shell, &s, &x);
    let second = b.mint(&shell, &s, &x);
    b.close(&s, &x);
    assert!(!verify(b, &shell, &first, &s, &x));
    // Not even when the same ids are pending again.
    b.open(&s, &x, &AppId::from("chat"));
    assert!(!verify(b, &shell, &second, &s, &x));
}

fn built_from_the_ids_decides_nothing<B: Bench>(b: &B, kind: fn(&str) -> Target) {
    let shell = Caller::shell();
    let (s, x) = (SessionId::from("s-1"), kind("x-1"));
    b.open(&s, &x, &AppId::from("chat"));
    let _ = b.mint(&shell, &s, &x);
    for guess in [
        format!("ua:{:?}:{s}:x-1", shell.scope),
        format!("ua:shell:{s}:x-1"),
        format!("ua-1-{s}-x-1"),
        "ua-1".to_owned(),
    ] {
        let t = UserActionToken(guess);
        assert!(!verify(b, &shell, &t, &s, &x), "{t:?}");
    }
    // A token is its whole text: with one character changed it
    // decides nothing, and the token it was made from is still good.
    let real = b.mint(&shell, &s, &x);
    let mut near = real.0.clone();
    let last = near.pop().map_or('0', |c| if c == '0' { '1' } else { '0' });
    near.push(last);
    assert!(!verify(b, &shell, &UserActionToken(near), &s, &x));
    assert!(verify(b, &shell, &real, &s, &x));
}

fn approvals_and_questions_do_not_mix<B: Bench>(b: &B) {
    let shell = Caller::shell();
    let s = SessionId::from("s-1");
    let (a, q) = (approval("x-1"), question("x-1"));
    b.open(&s, &a, &AppId::from("chat"));
    b.open(&s, &q, &AppId::from("chat"));
    let for_a = b.mint(&shell, &s, &a);
    let for_q = b.mint(&shell, &s, &q);
    assert!(!verify(b, &shell, &for_a, &s, &q), "an approval's token");
    assert!(!verify(b, &shell, &for_q, &s, &a), "a question's token");
    assert!(verify(b, &shell, &for_a, &s, &a));
    assert!(verify(b, &shell, &for_q, &s, &q));
}
