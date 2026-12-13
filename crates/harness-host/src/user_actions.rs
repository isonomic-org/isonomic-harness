// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! User-action tokens in memory, and [`contract`], the suite every
//! [`ScopeResolver`]'s user-action checks pass.
//!
//! A token is for one pending approval (or one open question) of one
//! session and one decider. It is good only for that decision or answer,
//! spent by the first one it verifies, and void once its approval is no
//! longer pending (its question no longer open), whatever ended it.
//! Tokens are opaque: one built from the ids decides nothing.

use crate::exec::lock;
use crate::traits::ScopeResolver;
use crate::types::*;
use harness_core::*;
use harness_policy::may_answer;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

/// What a person acts on in a session.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Target {
    /// Deciding a pending approval.
    Approval(ApprovalId),
    /// Answering an open question.
    Question(QuestionId),
    /// Answering an open ask call with values: its result.
    Result(CallId),
    /// An action on a shown component (a display call that lists
    /// actions), before one was sent for it.
    Action(CallId),
}

/// A pending approval or open question as the token store sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    /// The session's owner app.
    pub owner: AppId,
    /// When it was requested: a token is tied to this request.
    pub requested_at: Millis,
}

/// Looks up a pending approval or an open question.
pub type PendingLookup = dyn Fn(&SessionId, &Target) -> Option<Open> + Send + Sync;

/// What a live token is good for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Bound {
    decider: String,
    session: SessionId,
    target: Target,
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

    fn lookup(&self, session: &SessionId, target: &Target) -> Option<Open> {
        let f = lock(&self.pending).clone()?;
        f(session, target)
    }

    /// Keep only the tokens whose approval or question is still the
    /// pending one.
    fn prune(&self, live: &mut BTreeMap<UserActionToken, Bound>) {
        live.retain(|_, b| {
            self.lookup(&b.session, &b.target)
                .is_some_and(|o| o.requested_at == b.requested_at)
        });
    }

    pub(crate) fn mint(
        &self,
        caller: &Caller,
        session: &SessionId,
        target: Target,
    ) -> UserActionToken {
        let n = self.minted.fetch_add(1, SeqCst) + 1;
        let h = self.seed.hash_one((n, decider(caller), session, &target));
        let token = UserActionToken(format!("ua-{n}-{h:016x}"));
        let open = self
            .lookup(session, &target)
            .filter(|o| may_answer(&caller.scope, &o.owner).is_ok());
        let mut live = lock(&self.live);
        self.prune(&mut live);
        if let Some(o) = open {
            let b = Bound {
                decider: decider(caller),
                session: session.clone(),
                target,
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
        target: &Target,
    ) -> bool {
        let mut live = lock(&self.live);
        self.prune(&mut live);
        let good = live.get(token).is_some_and(|b| {
            b.decider == decider(caller) && &b.session == session && &b.target == target
        });
        if good {
            live.remove(token);
        }
        good
    }
}

/// In-memory scopes: tokens map to callers. User-action tokens follow
/// this module's rules: minted for one pending approval or open question
/// and one decider, spent by one use, void once it is not pending.
#[derive(Debug, Default)]
pub struct MemoryScopes {
    pub(crate) tokens: Mutex<BTreeMap<CapabilityToken, Caller>>,
    actions: UserActions,
    /// Apps that may not save skills; every other app may.
    no_skill_save: Mutex<BTreeSet<AppId>>,
}

impl MemoryScopes {
    /// Map a token the caller issued (an SDK testkit's `apps.grant`, say)
    /// to a caller.
    pub fn insert(&self, token: CapabilityToken, caller: Caller) {
        lock(&self.tokens).insert(token, caller);
    }

    /// Let `app` save skills or not (`ScopeResolver::may_save_skills`);
    /// every app may until told otherwise.
    pub fn allow_skill_save(&self, app: &AppId, allowed: bool) {
        let mut no = lock(&self.no_skill_save);
        if allowed {
            no.remove(app);
        } else {
            no.insert(app.clone());
        }
    }

    /// Where to look up pending approvals and open questions; with none,
    /// nothing is pending. `MemoryHost` points it at its own.
    pub fn watch_pending(
        &self,
        pending: impl Fn(&SessionId, &Target) -> Option<Open> + Send + Sync + 'static,
    ) {
        self.actions.watch(Arc::new(pending));
    }

    /// Mint a user-action token, as the window does when a person acts:
    /// good only if `approval` of `session` is pending and `caller` may
    /// decide it; otherwise a token that decides nothing.
    pub fn mint(
        &self,
        caller: &Caller,
        session: &SessionId,
        approval: &ApprovalId,
    ) -> UserActionToken {
        let x = Target::Approval(approval.clone());
        self.actions.mint(caller, session, x)
    }

    /// Mint a user-action token for answering: good only if `question` of
    /// `session` is open and `caller` may answer it; otherwise a token
    /// that answers nothing.
    pub fn mint_answer(
        &self,
        caller: &Caller,
        session: &SessionId,
        question: &QuestionId,
    ) -> UserActionToken {
        let x = Target::Question(question.clone());
        self.actions.mint(caller, session, x)
    }

    /// Mint a user-action token for any target: good only while `target`
    /// of `session` is open and `caller` may act on it.
    pub fn mint_for(
        &self,
        caller: &Caller,
        session: &SessionId,
        target: Target,
    ) -> UserActionToken {
        self.actions.mint(caller, session, target)
    }
}

impl ScopeResolver for MemoryScopes {
    fn resolve(&self, capability: &CapabilityToken) -> Result<Caller, HostError> {
        lock(&self.tokens)
            .get(capability)
            .cloned()
            .ok_or(HostError::Unauthorized)
    }

    fn verify_user_action(
        &self,
        caller: &Caller,
        token: &UserActionToken,
        session: &SessionId,
        approval: &ApprovalId,
    ) -> bool {
        let x = Target::Approval(approval.clone());
        self.actions.verify(caller, token, session, &x)
    }

    fn verify_answer_action(
        &self,
        caller: &Caller,
        token: &UserActionToken,
        session: &SessionId,
        question: &QuestionId,
    ) -> bool {
        let x = Target::Question(question.clone());
        self.actions.verify(caller, token, session, &x)
    }

    fn verify_action(
        &self,
        caller: &Caller,
        token: &UserActionToken,
        session: &SessionId,
        target: &Target,
    ) -> bool {
        self.actions.verify(caller, token, session, target)
    }

    fn may_save_skills(&self, app: &AppId) -> bool {
        !lock(&self.no_skill_save).contains(app)
    }
}

/// The user-action contract: what every [`ScopeResolver`] must do with
/// user-action tokens, for approvals and for questions alike.
/// [`crate::MemoryScopes`] passes it here; an engine's resolver runs the
/// same suite through a [`Bench`].
pub mod contract {
    use super::*;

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

    /// Run every check against fresh benches from `make`.
    pub fn run<B: Bench>(make: impl Fn() -> B) {
        for kind in [approval, question, result, action] {
            nothing_for_what_is_not_pending(&make(), kind);
            only_its_decider_session_and_target(&make(), kind);
            spent_by_one_use(&make(), kind);
            void_once_no_longer_pending(&make(), kind);
            built_from_the_ids_decides_nothing(&make(), kind);
        }
        approvals_and_questions_do_not_mix(&make());
        no_two_kinds_mix(&make());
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
}

#[cfg(test)]
mod tests {
    use super::contract::{run, Bench};
    use super::*;
    use crate::MemoryScopes;

    type Map = BTreeMap<(SessionId, Target), Open>;

    struct Scopes(MemoryScopes, Arc<Mutex<Map>>, AtomicU64);

    impl Scopes {
        fn new() -> Self {
            let open: Arc<Mutex<Map>> = Arc::default();
            let m = MemoryScopes::default();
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
        fn verify_action(
            &self,
            c: &Caller,
            t: &UserActionToken,
            s: &SessionId,
            x: &Target,
        ) -> bool {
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
    fn memory_scopes_pass_the_contract() {
        run(Scopes::new);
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
}
