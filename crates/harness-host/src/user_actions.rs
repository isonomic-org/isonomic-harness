// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! User-action tokens in memory, and [`contract`], the suite every
//! [`ScopeResolver`]'s user-action check passes.
//!
//! A token is for one pending approval of one session and one decider. It
//! is good only for that decision, spent by the first decision it
//! verifies, and void once its approval is no longer pending, whatever
//! ended it. Tokens are opaque: one built from the ids decides nothing.

use crate::exec::lock;
use crate::traits::ScopeResolver;
use crate::types::*;
use harness_core::*;
use harness_policy::may_answer;
use std::collections::BTreeMap;
use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

/// A pending approval as the token store sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    /// The session's owner app.
    pub owner: AppId,
    /// When it was requested: a token is tied to this request.
    pub requested_at: Millis,
}

/// Looks up a pending approval.
pub type PendingLookup = dyn Fn(&SessionId, &ApprovalId) -> Option<Open> + Send + Sync;

/// What a live token is good for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Bound {
    decider: String,
    session: SessionId,
    approval: ApprovalId,
    requested_at: Millis,
}

/// The live user-action tokens, and where to look up what is pending.
#[derive(Default)]
pub(crate) struct UserActions {
    minted: AtomicU64,
    seed: RandomState,
    live: Mutex<BTreeMap<UserActionToken, Bound>>,
    pending: Mutex<Option<Arc<PendingLookup>>>,
}

impl std::fmt::Debug for UserActions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserActions")
            .field("minted", &self.minted)
            .field("live", &lock(&self.live).len())
            .finish()
    }
}

fn decider(c: &Caller) -> String {
    format!("{:?}", c.scope)
}

impl UserActions {
    pub(crate) fn watch(&self, pending: Arc<PendingLookup>) {
        *lock(&self.pending) = Some(pending);
    }

    fn lookup(&self, session: &SessionId, approval: &ApprovalId) -> Option<Open> {
        let f = lock(&self.pending).clone()?;
        f(session, approval)
    }

    /// Keep only the tokens whose approval is still the pending one.
    fn prune(&self, live: &mut BTreeMap<UserActionToken, Bound>) {
        live.retain(|_, b| {
            self.lookup(&b.session, &b.approval)
                .is_some_and(|o| o.requested_at == b.requested_at)
        });
    }

    pub(crate) fn mint(
        &self,
        caller: &Caller,
        session: &SessionId,
        approval: &ApprovalId,
    ) -> UserActionToken {
        let n = self.minted.fetch_add(1, SeqCst) + 1;
        let h = self.seed.hash_one((n, decider(caller), session, approval));
        let token = UserActionToken(format!("ua-{n}-{h:016x}"));
        let open = self
            .lookup(session, approval)
            .filter(|o| may_answer(&caller.scope, &o.owner).is_ok());
        let mut live = lock(&self.live);
        self.prune(&mut live);
        if let Some(o) = open {
            let b = Bound {
                decider: decider(caller),
                session: session.clone(),
                approval: approval.clone(),
                requested_at: o.requested_at,
            };
            live.insert(token.clone(), b);
        }
        token
    }

    pub(crate) fn verify(
        &self,
        caller: &Caller,
        token: &UserActionToken,
        session: &SessionId,
        approval: &ApprovalId,
    ) -> bool {
        let mut live = lock(&self.live);
        self.prune(&mut live);
        let good = live.get(token).is_some_and(|b| {
            b.decider == decider(caller) && &b.session == session && &b.approval == approval
        });
        if good {
            live.remove(token);
        }
        good
    }
}

/// The user-action contract: what every [`ScopeResolver`] must do with
/// user-action tokens. [`crate::MemoryScopes`] passes it here; an engine's
/// resolver runs the same suite through a [`Bench`].
pub mod contract {
    use super::*;

    /// What the suite needs beside the resolver: a way to make approvals
    /// pending and end them, and to mint the token the window would.
    pub trait Bench: ScopeResolver {
        /// `approval` of `session`, a session `owner` owns, is now pending
        /// (a new request each time).
        fn open(&self, session: &SessionId, approval: &ApprovalId, owner: &AppId);
        /// `approval` of `session` is no longer pending without a decision
        /// through a token: decided by someone else, timed out, its turn
        /// cancelled or its session purged.
        fn close(&self, session: &SessionId, approval: &ApprovalId);
        /// The token the window mints when `caller` acts on `approval`.
        fn mint(
            &self,
            caller: &Caller,
            session: &SessionId,
            approval: &ApprovalId,
        ) -> UserActionToken;
    }

    fn ids(n: &str) -> (SessionId, ApprovalId) {
        (SessionId::from(n), ApprovalId::from("a-1"))
    }

    /// Run every check against fresh benches from `make`.
    pub fn run<B: Bench>(make: impl Fn() -> B) {
        nothing_for_what_is_not_pending(&make());
        only_its_decider_session_and_approval(&make());
        spent_by_one_decision(&make());
        void_once_no_longer_pending(&make());
        built_from_the_ids_decides_nothing(&make());
    }

    fn nothing_for_what_is_not_pending<B: Bench>(b: &B) {
        let shell = Caller::shell();
        let chat = Caller::app("chat", AppKind::FirstParty);
        let (s, a) = ids("s-1");
        let early = b.mint(&shell, &s, &a);
        b.open(&s, &a, &AppId::from("chat"));
        assert!(
            !b.verify_user_action(&shell, &early, &s, &a),
            "a token minted before its approval was pending decides nothing"
        );
        // Another app's session, a View and third-party code get nothing.
        for c in [
            Caller::app("docs", AppKind::FirstParty),
            Caller::app("chat", AppKind::View),
            Caller::app("chat", AppKind::ThirdParty),
        ] {
            let t = b.mint(&c, &s, &a);
            assert!(
                !b.verify_user_action(&c, &t, &s, &a),
                "{c:?} may not decide"
            );
        }
        // A session a third-party app owns is the shell's to decide.
        let (s2, a2) = ids("s-2");
        b.open(&s2, &a2, &AppId::from("widget"));
        let w = Caller::app("widget", AppKind::ThirdParty);
        let t = b.mint(&w, &s2, &a2);
        assert!(!b.verify_user_action(&w, &t, &s2, &a2));
        let t = b.mint(&shell, &s2, &a2);
        assert!(b.verify_user_action(&shell, &t, &s2, &a2));
        let t = b.mint(&chat, &s, &a);
        assert!(b.verify_user_action(&chat, &t, &s, &a));
    }

    fn only_its_decider_session_and_approval<B: Bench>(b: &B) {
        let shell = Caller::shell();
        let chat = Caller::app("chat", AppKind::FirstParty);
        let owner = AppId::from("chat");
        let (s, a) = ids("s-1");
        let (s2, _) = ids("s-2");
        let a2 = ApprovalId::from("a-2");
        b.open(&s, &a, &owner);
        b.open(&s2, &a, &owner);
        b.open(&s, &a2, &owner);
        let t = b.mint(&shell, &s, &a);
        assert!(!b.verify_user_action(&chat, &t, &s, &a), "another decider");
        assert!(
            !b.verify_user_action(&shell, &t, &s2, &a),
            "another session"
        );
        assert!(
            !b.verify_user_action(&shell, &t, &s, &a2),
            "another approval"
        );
        assert!(b.verify_user_action(&shell, &t, &s, &a), "its own decision");
    }

    fn spent_by_one_decision<B: Bench>(b: &B) {
        let shell = Caller::shell();
        let (s, a) = ids("s-1");
        b.open(&s, &a, &AppId::from("chat"));
        let t = b.mint(&shell, &s, &a);
        assert!(b.verify_user_action(&shell, &t, &s, &a));
        assert!(!b.verify_user_action(&shell, &t, &s, &a), "spent");
    }

    fn void_once_no_longer_pending<B: Bench>(b: &B) {
        let shell = Caller::shell();
        let (s, a) = ids("s-1");
        b.open(&s, &a, &AppId::from("chat"));
        let first = b.mint(&shell, &s, &a);
        let second = b.mint(&shell, &s, &a);
        b.close(&s, &a);
        assert!(!b.verify_user_action(&shell, &first, &s, &a));
        // Not even when the same ids are pending again.
        b.open(&s, &a, &AppId::from("chat"));
        assert!(!b.verify_user_action(&shell, &second, &s, &a));
    }

    fn built_from_the_ids_decides_nothing<B: Bench>(b: &B) {
        let shell = Caller::shell();
        let (s, a) = ids("s-1");
        b.open(&s, &a, &AppId::from("chat"));
        let _ = b.mint(&shell, &s, &a);
        for guess in [
            format!("ua:{:?}:{s}:{a}", shell.scope),
            format!("ua:shell:{s}:{a}"),
            format!("ua-1-{s}-{a}"),
            "ua-1".to_owned(),
        ] {
            let t = UserActionToken(guess);
            assert!(!b.verify_user_action(&shell, &t, &s, &a), "{t:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::contract::{run, Bench};
    use super::*;
    use crate::MemoryScopes;

    type Map = BTreeMap<(SessionId, ApprovalId), Open>;

    struct Scopes(MemoryScopes, Arc<Mutex<Map>>, AtomicU64);

    impl Scopes {
        fn new() -> Self {
            let open: Arc<Mutex<Map>> = Arc::default();
            let m = MemoryScopes::default();
            let o = open.clone();
            m.watch_pending(move |s, a| lock(&o).get(&(s.clone(), a.clone())).cloned());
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
    }

    impl Bench for Scopes {
        fn open(&self, s: &SessionId, a: &ApprovalId, owner: &AppId) {
            let at = self.2.fetch_add(1, SeqCst);
            let o = Open {
                owner: owner.clone(),
                requested_at: at,
            };
            lock(&self.1).insert((s.clone(), a.clone()), o);
        }
        fn close(&self, s: &SessionId, a: &ApprovalId) {
            lock(&self.1).remove(&(s.clone(), a.clone()));
        }
        fn mint(&self, c: &Caller, s: &SessionId, a: &ApprovalId) -> UserActionToken {
            self.0.mint(c, s, a)
        }
    }

    #[test]
    fn memory_scopes_pass_the_contract() {
        run(Scopes::new);
    }

    #[test]
    fn scopes_with_nothing_pending_mint_nothing() {
        let m = MemoryScopes::default();
        let (s, a) = (SessionId::from("s-1"), ApprovalId::from("a-1"));
        let t = m.mint(&Caller::shell(), &s, &a);
        assert!(!m.verify_user_action(&Caller::shell(), &t, &s, &a));
    }
}
