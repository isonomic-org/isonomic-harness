// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The token suite on the in-memory resolver, main's suite beside it, and
//! three broken resolvers that fail it where they break it.

use harness_core::*;
use harness_host::user_actions::contract::{run, run_tokens, Bench, TokenBench, TOKEN_CASES};
use harness_host::user_actions::{Open, Target};
use harness_host::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

type Map = Arc<Mutex<BTreeMap<(SessionId, Target), Open>>>;

/// How a resolver is broken.
#[derive(Clone, Copy, PartialEq)]
enum Broken {
    No,
    /// Does not remove a token that matched.
    KeepsTokens,
    /// Compares the approval id only.
    IgnoresDigest,
    /// Accepts a capture whose sources are a subset of the minted ones.
    SubsetSources,
}

struct Scopes {
    inner: MemoryScopes,
    open: Map,
    clock: Arc<ManualClock>,
    n: AtomicU64,
    broken: Broken,
    /// For a broken resolver: what each token was minted for.
    minted: Mutex<BTreeMap<UserActionToken, (Caller, SessionId, Target, u64)>>,
}

impl Scopes {
    fn new(broken: Broken) -> Self {
        let clock = Arc::new(ManualClock::new(0));
        let inner = MemoryScopes::new(clock.clone());
        let open: Map = Arc::default();
        let o = open.clone();
        inner.watch_pending(move |s, x| o.lock().unwrap().get(&(s.clone(), x.clone())).cloned());
        Scopes {
            inner,
            open,
            clock,
            n: AtomicU64::new(0),
            broken,
            minted: Mutex::default(),
        }
    }

    /// A broken resolver's own check.
    fn broken_verify(&self, c: &Caller, t: &UserActionToken, s: &SessionId, x: &Target) -> bool {
        let mut minted = self.minted.lock().unwrap();
        let Some((mc, ms, mx, at)) = minted.get(t).cloned() else {
            return false;
        };
        let young = self.clock.now_ms() < at + mx.lifetime_ms().unwrap_or(u64::MAX);
        let same = match (self.broken, &mx, x) {
            (
                Broken::IgnoresDigest,
                Target::Shown { approval: a, .. },
                Target::Shown { approval, .. },
            ) => a == approval,
            (
                Broken::SubsetSources,
                Target::Capture {
                    kind: k,
                    sources: m,
                },
                Target::Capture { kind, sources },
            ) => k == kind && sources.iter().all(|x| m.contains(x)),
            _ => mx.covers(x),
        };
        let good = mc == *c && ms == *s && same && young;
        if good && self.broken != Broken::KeepsTokens {
            minted.remove(t);
        }
        good
    }
}

impl ScopeResolver for Scopes {
    fn resolve(&self, c: &CapabilityToken) -> Result<Caller, HostError> {
        self.inner.resolve(c)
    }
    fn verify_user_action(
        &self,
        c: &Caller,
        t: &UserActionToken,
        s: &SessionId,
        a: &ApprovalId,
    ) -> bool {
        self.inner.verify_user_action(c, t, s, a)
    }
    fn verify_answer_action(
        &self,
        c: &Caller,
        t: &UserActionToken,
        s: &SessionId,
        q: &QuestionId,
    ) -> bool {
        self.inner.verify_answer_action(c, t, s, q)
    }
    fn verify_action(&self, c: &Caller, t: &UserActionToken, s: &SessionId, x: &Target) -> bool {
        match self.broken {
            Broken::No => self.inner.verify_action(c, t, s, x),
            _ => self.broken_verify(c, t, s, x),
        }
    }
}

impl Bench for Scopes {
    fn open(&self, s: &SessionId, x: &Target, owner: &AppId) {
        let o = Open {
            owner: owner.clone(),
            requested_at: self.n.fetch_add(1, SeqCst),
        };
        self.open.lock().unwrap().insert((s.clone(), x.clone()), o);
    }
    fn close(&self, s: &SessionId, x: &Target) {
        self.open.lock().unwrap().remove(&(s.clone(), x.clone()));
    }
    fn mint(&self, c: &Caller, s: &SessionId, x: &Target) -> UserActionToken {
        let t = match x {
            Target::Approval(a) => self.inner.mint(c, s, a),
            Target::Question(q) => self.inner.mint_answer(c, s, q),
            other => self.inner.mint_for(c, s, other.clone()),
        };
        let at = self.clock.now_ms();
        let minted = (c.clone(), s.clone(), x.clone(), at);
        self.minted.lock().unwrap().insert(t.clone(), minted);
        t
    }
}

impl TokenBench for Scopes {
    fn advance(&self, ms: u64) {
        self.clock.advance(ms);
    }
}

// T-PRM-10-1, T-PRM-10-2, T-PRM-11-1, T-PRM-11-2: cases 1, 2, 7 and 8.
#[test]
fn memory_scopes_pass_the_token_suite() {
    assert_eq!(run_tokens(|| Scopes::new(Broken::No)), TOKEN_CASES.len());
    assert_eq!(TOKEN_CASES.len(), 12);
    // Main's suite still passes on the same resolver.
    run(|| Scopes::new(Broken::No));
}

#[test]
#[should_panic(expected = "approval_token_verifies_once")]
fn keeps_tokens_fails_the_suite() {
    run_tokens(|| Scopes::new(Broken::KeepsTokens));
}

#[test]
#[should_panic(expected = "approval_token_for_other_input_fails")]
fn ignores_digest_fails_the_suite() {
    run_tokens(|| Scopes::new(Broken::IgnoresDigest));
}

#[test]
#[should_panic(expected = "capture_token_sources_must_be_equal_as_a_set")]
fn subset_sources_fails_the_suite() {
    run_tokens(|| Scopes::new(Broken::SubsetSources));
}
