// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The traits the engine implements. Each has an in-memory implementation
//! in `memory.rs`. `SessionStore` is harness-log's; `MemoryStore` and
//! `MemoryResolver` are harness-memory's, with `FakeMemoryStore` there.

use crate::types::*;
use harness_core::future::{BoxFuture, BoxStream};
use harness_core::*;
use harness_log::{ModelEvent, ModelRequest, StoreError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub use crate::cancel::{CancelToken, Cancelled};
pub use harness_log::SessionStore;
pub use harness_memory::{MemoryResolver, MemoryStore, Resolved};

/// A streamed model event.
pub type ModelChunk = ModelEvent;
/// A model failure; `transient` errors are retried.
pub type ModelError = ErrorInfo;

/// What a model can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelCaps {
    /// It continues an assistant prefix.
    pub prefill: bool,
    /// It reasons.
    pub reasoning: bool,
    /// It calls tools.
    pub tools: bool,
    /// Its context size in tokens.
    pub context_tokens: u64,
    /// Tokens per 1,000 ASCII letters, measured by the engine with the
    /// model's tokenizer over its fixed sample text. `None`: not measured;
    /// the estimate counts 250.
    pub tokens_per_kchar: Option<u32>,
    /// It takes pictures. False for every model that does not say
    /// otherwise.
    pub vision: bool,
    /// Measured reading rate, in thousandths of a token a second; `None`:
    /// not measured. With `write_mtps` it says whether a dictation's
    /// clean-up is quick enough for `polish = "auto"`.
    pub read_mtps: Option<u32>,
    /// Measured writing rate, in thousandths of a token a second.
    pub write_mtps: Option<u32>,
}

/// The models.
pub trait ModelClient: Send + Sync {
    /// What `model` can do.
    fn caps(&self, model: &str) -> ModelCaps;
    /// Stream a request.
    fn stream(
        &self,
        req: ModelRequest,
        cancel: CancelToken,
    ) -> BoxStream<'static, Result<ModelChunk, ModelError>>;
}

/// Why a client tool call could not be delivered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelError(pub String);

/// Delivers client tool calls to apps.
pub trait ClientToolChannel: Send + Sync {
    /// Hand `call` to `app`; the result comes back through
    /// `client_tool_result`.
    fn invoke(
        &self,
        app: &AppId,
        s: &SessionId,
        call: &ToolCall,
    ) -> BoxFuture<'static, Result<(), ChannelError>>;
    /// Whether the app is connected.
    fn is_connected(&self, app: &AppId) -> bool;
}

/// Turns capability tokens into callers and checks user actions.
pub trait ScopeResolver: Send + Sync {
    /// The caller a token stands for.
    fn resolve(&self, capability: &CapabilityToken) -> Result<Caller, HostError>;
    /// Whether `token` was minted by a person acting on `approval` of
    /// `session`, for `caller` to decide it. Approval ids repeat across
    /// sessions. The host asks only for an approval that is pending and
    /// that `caller` may decide, right before it takes the decision.
    ///
    /// The contract an engine's resolver meets
    /// ([`crate::user_actions::contract`] checks it):
    /// - **Bound.** A token is minted for one approval of one session and
    ///   one decider (the app named, or the shell), and is good for that
    ///   decision only: any other caller, session or approval gets `false`.
    /// - **Only while pending.** Nothing is minted for an approval that is
    ///   not pending or that the decider may not decide; such a token
    ///   never verifies. Every token for an approval is void once it is no
    ///   longer pending, whatever ended it (decided by anyone, timed out,
    ///   its turn cancelled, its session purged), even if the same ids are
    ///   pending again later.
    /// - **Single use.** The first `true` spends the token.
    /// - **Opaque.** A token cannot be worked out from the ids: an engine
    ///   draws it from a secure random source.
    ///
    /// The host does not hold its own lock across this call, so the
    /// resolver checks again, as it verifies, that the approval is still
    /// pending (it learns that one ended from its `approval.decision`, or
    /// from the host's pending list). A token that verifies just as the
    /// approval ends is spent, and the loop refuses the late decision. A
    /// resolver may expire a token sooner and cap how many it keeps per
    /// approval and decider.
    fn verify_user_action(
        &self,
        caller: &Caller,
        token: &UserActionToken,
        session: &SessionId,
        approval: &ApprovalId,
    ) -> bool;
    /// Whether sessions of `app` may be offered `skill_save`, whatever
    /// their preset says: an app the engine has not let save skills gets
    /// no such tool. Asked when a session is created or loaded, and again
    /// at every `skill_save` call (refused without asking anyone), so a
    /// session opened or forked while the app could save cannot save after.
    /// The default lets every app, as the preset decides; an engine that
    /// gives apps this right one by one overrides it.
    fn may_save_skills(&self, _app: &AppId) -> bool {
        true
    }
    /// What sessions of `app`, and `app` itself through the host's memory
    /// calls, may do with memory; `None` when the person has memory off,
    /// or the app holds no memory grant. Asked when a session starts or
    /// loads, at each turn, and at every memory call, so turning memory
    /// off stops every read and write. The default is `None`: an engine
    /// that keeps memory grants overrides it.
    fn memory_grant(&self, _app: &AppId) -> Option<MemoryGrant> {
        None
    }
    /// Whether `token` was minted by a person answering `question` of
    /// `session`, for `caller` to answer it. Question ids repeat across
    /// sessions. The host asks only for a question that is open and that
    /// `caller` may answer, right before it takes the answer.
    ///
    /// The same contract as [`Self::verify_user_action`], for a question:
    /// bound to one open question of one session and one caller; nothing
    /// minted for a question that is not open or that the caller may not
    /// answer; every token for a question void once it is answered or
    /// closed (its turn cancelled, its session purged); spent by the first
    /// `true`; opaque. A token for an approval never answers a question,
    /// nor the other way round.
    fn verify_answer_action(
        &self,
        caller: &Caller,
        token: &UserActionToken,
        session: &SessionId,
        question: &QuestionId,
    ) -> bool;
    /// Whether `token` was minted by a person acting on `target` of
    /// `session`, for `caller`: the same contract, for every kind of
    /// target, including an ask call's answer
    /// ([`Target::Result`](crate::user_actions::Target::Result): open
    /// while the call is recorded and has no result) and an action on a
    /// shown component ([`Target::Action`](crate::user_actions::Target::Action):
    /// open while the display call is shown, lists actions and has had
    /// none). A token for one kind never acts on another. The default
    /// asks the two methods above for an approval or a question and
    /// refuses every other kind, so a resolver that does not implement
    /// it lets no ask answer with values and no component action
    /// through; [`crate::user_actions::contract`] fails for it.
    fn verify_action(
        &self,
        caller: &Caller,
        token: &UserActionToken,
        session: &SessionId,
        target: &crate::user_actions::Target,
    ) -> bool {
        use crate::user_actions::Target;
        match target {
            Target::Approval(a) => self.verify_user_action(caller, token, session, a),
            // A resolver that knows no digest decides the approval by its
            // own rule.
            Target::Shown { approval, .. } => {
                self.verify_user_action(caller, token, session, approval)
            }
            Target::Question(q) => self.verify_answer_action(caller, token, session, q),
            _ => false,
        }
    }
}

/// A stored blob and who owns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blob {
    /// The owner app.
    pub owner: AppId,
    /// The session.
    pub session: SessionId,
    /// Its type.
    pub media_type: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// What a blob is, without its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobMeta {
    /// The owner app.
    pub owner: AppId,
    /// The session.
    pub session: SessionId,
    /// Its type.
    pub media_type: String,
    /// Its length in bytes.
    pub size: u64,
}

/// Attachments and artifact bodies.
pub trait BlobStore: Send + Sync {
    /// Store a blob.
    fn put(
        &self,
        owner: &AppId,
        s: &SessionId,
        media_type: &str,
        bytes: Vec<u8>,
    ) -> BoxFuture<'static, Result<BlobId, StoreError>>;
    /// Read a blob.
    fn get(&self, id: &BlobId) -> BoxFuture<'static, Result<Blob, StoreError>>;
    /// What a blob is, without reading its bytes: the host's owner check
    /// on an attachment asks only this. The default reads the blob; a
    /// store that keeps the facts apart answers without the bytes.
    fn meta(&self, id: &BlobId) -> BoxFuture<'static, Result<BlobMeta, StoreError>> {
        let blob = self.get(id);
        Box::pin(async move {
            let b = blob.await?;
            Ok(BlobMeta {
                size: b.bytes.len() as u64,
                owner: b.owner,
                session: b.session,
                media_type: b.media_type,
            })
        })
    }
    /// Delete every blob of these sessions; returns how many.
    fn delete_for(&self, sessions: &[SessionId]) -> BoxFuture<'static, Result<u64, StoreError>>;
}

/// Runs background work.
pub trait Spawner: Send + Sync {
    /// Run `task` to completion in the background.
    fn spawn(&self, task: BoxFuture<'static, ()>);
    /// A future that completes after `ms` of the host's clock.
    fn sleep(&self, ms: u64) -> BoxFuture<'static, ()>;
}

/// The person's locale for a session, as the engine knows it: what the
/// context link adds. Addition to the published API: the engine owns the
/// time zone and language.
pub trait Locale: Send + Sync {
    /// The request context at `now`; `location` only when the person opted
    /// in for this session.
    fn context(
        &self,
        app: &AppId,
        s: &SessionId,
        now: Millis,
        location_opt_in: bool,
    ) -> RequestContext;
}

/// A fault in a session's work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A panic, with its message.
    Panic(String),
}

/// A task run for a session.
#[derive(Clone, Debug)]
pub struct RunHandle {
    /// The session.
    pub session: SessionId,
    fault: Arc<std::sync::Mutex<Option<Fault>>>,
    done: Arc<AtomicBool>,
}

impl RunHandle {
    pub(crate) fn new(session: SessionId) -> Self {
        Self {
            session,
            fault: Arc::default(),
            done: Arc::default(),
        }
    }
    /// The fault, if the task panicked.
    pub fn fault(&self) -> Option<Fault> {
        self.fault.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// Whether the task finished (or faulted).
    pub fn finished(&self) -> bool {
        self.done.load(Ordering::SeqCst)
    }
    pub(crate) fn report(&self, fault: Option<Fault>) {
        *self.fault.lock().unwrap_or_else(|e| e.into_inner()) = fault;
        self.done.store(true, Ordering::SeqCst);
    }
}

/// Runs each session's work; panics and hangs are reported, never
/// propagated. Milestone 0 runs in process; the trait lets loops move into
/// a supervised worker process later.
pub trait Executor: Send + Sync {
    /// Run `task` for `session`.
    fn run(&self, session: SessionId, task: BoxFuture<'static, ()>) -> RunHandle;
}
