// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! User-action tokens in memory, and [`contract`], the suite every
//! [`ScopeResolver`]'s user-action checks pass.
//!
//! A token is for one pending approval (or one open question) of one
//! session and one decider. It is good only for that decision or answer,
//! spent by the first one it verifies, and void once its approval is no
//! longer pending (its question no longer open), whatever ended it.
//! Tokens are opaque: one built from the ids decides nothing. A token for
//! an approval as it was shown ([`Target::Shown`]) also needs the digest
//! of what the card showed, and every token is good only for its
//! lifetime (`harness_policy::token`).

use crate::exec::lock;
use crate::traits::ScopeResolver;
use crate::types::*;
use harness_core::capture::{CaptureKind, CaptureSource};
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
    /// Starting one capture of this kind from exactly these sources. It
    /// can be minted while the session is loaded and good, and a resolver
    /// lets it expire [`CAPTURE_TOKEN_MS`] after it was.
    Capture {
        /// What it is for.
        kind: CaptureKind,
        /// What it listens to.
        sources: Vec<CaptureSource>,
    },
    /// Resuming this paused capture of the session (`Host::resume_capture`),
    /// for [`CAPTURE_TOKEN_MS`]: listening again takes the person's hand.
    Resume {
        /// The capture.
        capture: CaptureId,
    },
    /// Typing a finished dictation's text again at the current focus
    /// (`Host::redeliver_capture`, paste last), for [`CAPTURE_TOKEN_MS`].
    Redeliver {
        /// The dictation.
        capture: CaptureId,
    },
    /// Deciding a pending approval as its card showed it: the digest is
    /// `harness_policy::token::approval_digest` of the request, its tool
    /// and its input. The host verifies a decision with this target; a
    /// token minted for [`Target::Approval`] (no digest) does not pass it.
    /// A resolver that knows no digest answers it through
    /// `verify_user_action` by its own rule.
    Shown {
        /// The approval.
        approval: ApprovalId,
        /// The digest of what was shown.
        digest: String,
    },
    /// Rewinding a session to before this turn, taking back `what`
    /// (`Host::rewind_session`), for [`REWIND_TOKEN_MS`]. A token for one
    /// `what` is not good for another.
    Rewind {
        /// The first turn taken back.
        before: TurnId,
        /// What is taken back.
        what: RewindWhat,
    },
    /// Undoing this rewind of the session (`Host::rewind_undo`), for
    /// [`REWIND_TOKEN_MS`].
    RewindUndo {
        /// The rewind's id, like `rwd_0001`.
        rewind: String,
    },
    /// Undoing the file change of one call of the session, for the
    /// person (`Host::undo_change`). Good while the session is loaded and
    /// good, for [`REWIND_TOKEN_MS`].
    Undo {
        /// The call whose change goes.
        call: CallId,
    },
    /// Typing a line into one running process of the session, for the
    /// person (`Host::type_to_process`). Good while the session is
    /// loaded and good, for [`PROCESS_INPUT_TOKEN_MS`].
    ProcessInput {
        /// The process id, like `p1`.
        process: String,
    },
    /// Taking over this page of the session's browser, for the person
    /// (`Host::browser_take_over`), for [`BROWSER_TOKEN_MS`].
    BrowserTakeOver {
        /// The page id, like `p1`.
        page: String,
    },
    /// Showing the window of this page (`Host::browser_show`), for
    /// [`BROWSER_TOKEN_MS`].
    BrowserShow {
        /// The page id, like `p1`.
        page: String,
    },
    /// Replacing the person's refused sites (`Host::set_web_deny`), for
    /// [`WEB_DENY_TOKEN_MS`].
    WebDeny,
    /// Marking an app's instruction file, at this hash, as the person's
    /// own (`Host::trust_instructions`), for [`WEB_DENY_TOKEN_MS`].
    TrustNotes {
        /// The app the folder is linked for.
        app: AppId,
        /// The folder's label.
        folder: String,
        /// The directory inside it; empty for the top.
        dir: String,
        /// The file's hash, as the person was shown it.
        hash: String,
    },
}

pub use harness_policy::token::{
    APPROVAL_TOKEN_MS, BROWSER_TOKEN_MS, CAPTURE_TOKEN_MS, PROCESS_INPUT_TOKEN_MS, REWIND_TOKEN_MS,
    WEB_DENY_TOKEN_MS,
};

impl Target {
    /// How long a token for this is good, from minting; `None` for one
    /// that lives while its target is open.
    pub fn lifetime_ms(&self) -> Option<u64> {
        match self {
            Target::Approval(_) | Target::Question(_) | Target::Shown { .. } => {
                Some(APPROVAL_TOKEN_MS)
            }
            Target::Capture { .. } | Target::Resume { .. } | Target::Redeliver { .. } => {
                Some(CAPTURE_TOKEN_MS)
            }
            Target::Rewind { .. } | Target::RewindUndo { .. } | Target::Undo { .. } => {
                Some(REWIND_TOKEN_MS)
            }
            Target::ProcessInput { .. } => Some(PROCESS_INPUT_TOKEN_MS),
            Target::BrowserTakeOver { .. } | Target::BrowserShow { .. } => Some(BROWSER_TOKEN_MS),
            Target::WebDeny | Target::TrustNotes { .. } => Some(WEB_DENY_TOKEN_MS),
            Target::Result(_) | Target::Action(_) => None,
        }
    }

    /// Whether a token minted for `self` acts on `asked`: the same
    /// target, with a capture's sources compared as a set. A token minted
    /// without a digest never decides an approval as shown; it is good
    /// only through `verify_user_action`.
    pub fn covers(&self, asked: &Target) -> bool {
        let set = |s: &[CaptureSource]| s.iter().cloned().collect::<BTreeSet<_>>();
        match (self, asked) {
            (
                Target::Capture { kind, sources },
                Target::Capture {
                    kind: k,
                    sources: s,
                },
            ) => kind == k && set(sources) == set(s),
            _ => self == asked,
        }
    }

    /// What is looked up as pending for it.
    fn pending(&self) -> Target {
        match self {
            Target::Shown { approval, .. } => Target::Approval(approval.clone()),
            other => other.clone(),
        }
    }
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
    /// When it expires, if it does.
    until: Option<Millis>,
}

/// The live user-action tokens, and where to look up what is pending.
#[derive(Default)]
pub(crate) struct UserActions {
    minted: AtomicU64,
    seed: RandomState,
    live: Mutex<BTreeMap<UserActionToken, Bound>>,
    pending: Mutex<Option<Arc<PendingLookup>>>,
    clock: Mutex<Option<Arc<dyn Clock>>>,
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

    fn now(&self) -> Option<Millis> {
        lock(&self.clock).as_ref().map(|c| c.now_ms())
    }

    fn lookup(&self, session: &SessionId, target: &Target) -> Option<Open> {
        let f = lock(&self.pending).clone()?;
        f(session, &target.pending())
    }

    /// Keep only the tokens inside their lifetime whose approval or
    /// question is still the pending one. Without a clock the time is 0,
    /// and a token for a capture, whose age must be known, is good for
    /// nothing.
    fn prune(&self, live: &mut BTreeMap<UserActionToken, Bound>) {
        let now = self.now();
        live.retain(|_, b| match (b.until, now) {
            (None, _) => true,
            (Some(until), Some(now)) => until > now,
            (Some(until), None) => {
                let timed = matches!(
                    b.target,
                    Target::Capture { .. } | Target::Resume { .. } | Target::Redeliver { .. }
                );
                until > 0 && !timed
            }
        });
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
            let until = target.lifetime_ms().map(|ms| self.now().unwrap_or(0) + ms);
            let b = Bound {
                until,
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
            b.decider == decider(caller) && &b.session == session && b.target.covers(target)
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
    /// The apps' memory grants; none until set.
    memory: Mutex<BTreeMap<AppId, crate::MemoryGrant>>,
}

impl MemoryScopes {
    /// In-memory scopes whose tokens age by `clock`. `default()` runs on
    /// no clock: its time is 0, so a token never ages, and a capture
    /// token is good for nothing.
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        let scopes = Self::default();
        scopes.use_clock(clock);
        scopes
    }

    /// Map a token the caller issued (an SDK testkit's `apps.grant`, say)
    /// to a caller.
    pub fn insert(&self, token: CapabilityToken, caller: Caller) {
        lock(&self.tokens).insert(token, caller);
    }

    /// Give `app` a memory grant, or take it away with `None`
    /// (`ScopeResolver::memory_grant`). No app has one until told.
    pub fn set_memory(&self, app: &AppId, grant: Option<crate::MemoryGrant>) {
        let mut all = lock(&self.memory);
        match grant {
            Some(g) => all.insert(app.clone(), g),
            None => all.remove(app),
        };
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

    /// The clock tokens expire by. With none a token for a capture is
    /// good for nothing. `MemoryHost` gives its own.
    pub fn use_clock(&self, clock: Arc<dyn Clock>) {
        *lock(&self.actions.clock) = Some(clock);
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

    fn memory_grant(&self, app: &AppId) -> Option<crate::MemoryGrant> {
        lock(&self.memory).get(app).copied()
    }
}

/// The user-action contract: what every [`ScopeResolver`] must do with
/// user-action tokens, for approvals and for questions alike.
/// [`crate::MemoryScopes`] passes it here; an engine's resolver runs the
/// same suite through a [`Bench`].
pub mod contract;

#[cfg(test)]
#[path = "user_actions_tests.rs"]
mod tests;
