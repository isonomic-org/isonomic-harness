// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The user-action tokens in memory: [`MemoryScopes`] passes the
//! [`contract`](super::contract) and keeps tokens apart by kind.

use super::contract::{run, Bench};
use super::*;
use crate::MemoryScopes;

type Map = BTreeMap<(SessionId, Target), Open>;

struct Scopes(MemoryScopes, Arc<Mutex<Map>>, AtomicU64);

impl Scopes {
    fn new() -> Self {
        let open: Arc<Mutex<Map>> = Arc::default();
        let m = MemoryScopes::default();
        m.use_clock(Arc::new(crate::ManualClock::new(1_000)));
        let o = open.clone();
        m.watch_pending(move |s, x| lock(&o).get(&(s.clone(), x.clone())).cloned());
        Scopes(m, open, AtomicU64::new(0))
    }
}

impl ScopeResolver for Scopes {
    fn resolve(&self, c: &CapabilityToken) -> Result<Caller, HostError> {
        self.0.resolve(c)
    }
    fn verify_user_action(
        &self,
        c: &Caller,
        t: &UserActionToken,
        s: &SessionId,
        a: &ApprovalId,
    ) -> bool {
        self.0.verify_user_action(c, t, s, a)
    }
    fn verify_answer_action(
        &self,
        c: &Caller,
        t: &UserActionToken,
        s: &SessionId,
        q: &QuestionId,
    ) -> bool {
        self.0.verify_answer_action(c, t, s, q)
    }
    fn verify_action(&self, c: &Caller, t: &UserActionToken, s: &SessionId, x: &Target) -> bool {
        self.0.verify_action(c, t, s, x)
    }
}

/// A resolver that leaves `verify_action` to its default.
struct Older(Scopes);

impl ScopeResolver for Older {
    fn resolve(&self, c: &CapabilityToken) -> Result<Caller, HostError> {
        self.0.resolve(c)
    }
    fn verify_user_action(
        &self,
        c: &Caller,
        t: &UserActionToken,
        s: &SessionId,
        a: &ApprovalId,
    ) -> bool {
        self.0.verify_user_action(c, t, s, a)
    }
    fn verify_answer_action(
        &self,
        c: &Caller,
        t: &UserActionToken,
        s: &SessionId,
        q: &QuestionId,
    ) -> bool {
        self.0.verify_answer_action(c, t, s, q)
    }
}

#[test]
fn a_resolver_left_at_the_default_lets_no_answer_or_action_through() {
    let b = Older(Scopes::new());
    let (shell, s) = (Caller::shell(), SessionId::from("s-1"));
    for x in [Target::Result("c-1".into()), Target::Action("c-1".into())] {
        b.0.open(&s, &x, &AppId::from("chat"));
        let t = b.0.mint(&shell, &s, &x);
        assert!(!b.verify_action(&shell, &t, &s, &x), "{x:?}");
    }
    let a = Target::Approval("a-1".into());
    b.0.open(&s, &a, &AppId::from("chat"));
    let t = b.0.mint(&shell, &s, &a);
    assert!(
        b.verify_action(&shell, &t, &s, &a),
        "the default asks the old method"
    );
}

impl Bench for Scopes {
    fn open(&self, s: &SessionId, x: &Target, owner: &AppId) {
        let at = self.2.fetch_add(1, SeqCst);
        let o = Open {
            owner: owner.clone(),
            requested_at: at,
        };
        lock(&self.1).insert((s.clone(), x.clone()), o);
    }
    fn close(&self, s: &SessionId, x: &Target) {
        lock(&self.1).remove(&(s.clone(), x.clone()));
    }
    fn mint(&self, c: &Caller, s: &SessionId, x: &Target) -> UserActionToken {
        match x {
            Target::Approval(a) => self.0.mint(c, s, a),
            Target::Question(q) => self.0.mint_answer(c, s, q),
            other => self.0.mint_for(c, s, other.clone()),
        }
    }
}

#[test]
fn a_token_without_a_digest_does_not_decide_an_approval_as_shown() {
    let b = Scopes::new();
    let (shell, s) = (Caller::shell(), SessionId::from("s-1"));
    let a = ApprovalId::from("a-1");
    b.open(&s, &Target::Approval(a.clone()), &AppId::from("chat"));
    let shown = Target::Shown {
        approval: a.clone(),
        digest: "d".into(),
    };
    let bare = b.0.mint(&shell, &s, &a);
    assert!(!b.verify_action(&shell, &bare, &s, &shown));
    assert!(
        b.verify_user_action(&shell, &bare, &s, &a),
        "still good the old way"
    );
    let t = b.0.mint_for(&shell, &s, shown.clone());
    assert!(b.verify_action(&shell, &t, &s, &shown));
}

#[test]
fn memory_scopes_pass_the_contract() {
    run(Scopes::new);
    let t = super::contract::tally(Scopes::new);
    assert_eq!(t.ran, super::contract::CASES);
    assert!(t.skipped.is_empty());
}

#[test]
fn a_token_for_a_capture_is_good_for_ten_seconds() {
    let clock = Arc::new(crate::ManualClock::new(1_000));
    let (shell, s) = (Caller::shell(), SessionId::from("s-1"));
    let x = Target::Capture {
        kind: CaptureKind::Dictation,
        sources: vec![CaptureSource::Mic],
    };
    let m = MemoryScopes::default();
    m.watch_pending(|_, _| {
        Some(Open {
            owner: AppId::from("chat"),
            requested_at: 1,
        })
    });
    // Without a clock its age is not known.
    let t = m.mint_for(&shell, &s, x.clone());
    assert!(!m.verify_action(&shell, &t, &s, &x));
    m.use_clock(clock.clone());
    for (age, good) in [(CAPTURE_TOKEN_MS - 1, true), (CAPTURE_TOKEN_MS, false)] {
        let t = m.mint_for(&shell, &s, x.clone());
        clock.advance(age);
        assert_eq!(m.verify_action(&shell, &t, &s, &x), good, "{age} ms");
    }
}

#[test]
fn scopes_with_nothing_pending_mint_nothing() {
    let m = MemoryScopes::default();
    let (s, a) = (SessionId::from("s-1"), ApprovalId::from("a-1"));
    let t = m.mint(&Caller::shell(), &s, &a);
    assert!(!m.verify_user_action(&Caller::shell(), &t, &s, &a));
    let q = QuestionId::from("q-1");
    let t = m.mint_answer(&Caller::shell(), &s, &q);
    assert!(!m.verify_answer_action(&Caller::shell(), &t, &s, &q));
}
