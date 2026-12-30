// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The host's arguments, results and errors (`docs/host-api.md`).

use harness_core::*;
use harness_log::StoreError;
use harness_policy::Limits;
use harness_preset::{Ceiling, Diagnostic};
use harness_tools::Tool;
use std::sync::Arc;

pub use harness_policy::{
    AppKind, Caller as Scope, DecisionInput, PendingApproval, UserActionToken,
};

/// Who is calling: the scope from the capability token, and who it acts for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    /// The shell, or an app and its kind.
    pub scope: Scope,
    /// The person or agent.
    pub principal: Principal,
}

impl Caller {
    /// The shell, acting for the person.
    pub fn shell() -> Self {
        Caller {
            scope: Scope::Shell,
            principal: Principal {
                kind: PrincipalKind::User,
                id: None,
            },
        }
    }

    /// An app, acting for the person.
    pub fn app(app: &str, kind: AppKind) -> Self {
        Caller {
            scope: Scope::App {
                app: AppId::from(app),
                kind,
            },
            principal: Principal {
                kind: PrincipalKind::User,
                id: None,
            },
        }
    }

    /// The app sessions created by this caller belong to.
    pub fn owner(&self) -> AppId {
        self.scope
            .app()
            .cloned()
            .unwrap_or_else(|| AppId::from("shell"))
    }

    /// Who decided, for the log.
    pub fn decider(&self) -> Decider {
        match &self.scope {
            Scope::Shell => Decider {
                scope: DeciderScope::Shell,
                app: None,
            },
            Scope::App { app, .. } => Decider {
                scope: DeciderScope::App,
                app: Some(app.clone()),
            },
        }
    }
}

/// A capability token, as the broker hands it over.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CapabilityToken(pub String);

/// Why a call failed. Later revisions add variants: a caller outside the
/// host matches with a wildcard arm.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum HostError {
    /// No such thing in the caller's scope (also another app's ids).
    NotFound,
    /// The caller may not do this.
    Unauthorized,
    /// Milestone 0 runs interactive sessions only.
    ClassNotSupported(SessionClass),
    /// The preset did not validate.
    InvalidPreset(Vec<Diagnostic>),
    /// The preset a stored session was created from is not kept, so the
    /// session cannot run; it never runs on another preset instead.
    PresetMissing(PresetRef),
    /// A fork point that is not a turn boundary.
    NotAtTurnBoundary,
    /// Continue is not possible, and why.
    ContinueRefused(String),
    /// Views and third-party code may not decide approvals.
    NotAllowedToDecide,
    /// No verified user-action token.
    MissingUserAction,
    /// The approval was already decided.
    AlreadyDecided,
    /// The session failed and takes no more input.
    SessionFailed,
    /// Client tool registrations must be client tools with free names.
    InvalidTools(String),
    /// Input the host does not take (an empty message, a title that is too
    /// long or not plain text), and why.
    InvalidInput(String),
    /// The store failed.
    Store(StoreError),
    /// The model failed outside a turn.
    Model(ErrorInfo),
    /// A memory call was refused or failed: a stable code (`memory.…`)
    /// and a sentence that never quotes the memory's text.
    Memory {
        /// The code.
        code: String,
        /// The sentence.
        message: String,
    },
    /// A capture did not start, or is not running: a stable code
    /// (`harness_core::senses::errors`) and a sentence for the person.
    Capture {
        /// The code.
        code: String,
        /// The sentence.
        message: String,
    },
    /// A tool's own refusal, for a call the person made through the host
    /// (an undo): the tool's stable code and its sentence.
    Tool {
        /// The code, like `files.changed_since`.
        code: String,
        /// The sentence.
        message: String,
    },
    /// A turn is running and the call needs the session idle, or as many
    /// messages wait for it as may.
    Busy,
    /// A sense failed: its code (`senses.unavailable`, ...) and message.
    Sense(String, String),
    /// A compaction was asked for and there is nothing to gain.
    NothingToCompact,
}

impl From<StoreError> for HostError {
    fn from(e: StoreError) -> Self {
        HostError::Store(e)
    }
}

/// The answer of [`Host::compact_session`](crate::Host::compact_session).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompactReport {
    /// The estimate of the next request as the log stands, in tokens.
    pub tokens_now: u64,
    /// The estimate expected after the compaction.
    pub tokens_expected: u64,
}

/// How much of the user's memory an app is granted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UserMemory {
    /// None of it.
    #[default]
    None,
    /// It reads the user's memory.
    Read,
    /// It reads and changes the user's memory.
    ReadWrite,
}

/// What an app may do with memory, while the person has memory on
/// (`ScopeResolver::memory_grant`). A View is never given the user's
/// memory, whatever its grant says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryGrant {
    /// The user's memory.
    pub user: UserMemory,
    /// Its own app memory, read and written.
    pub app: bool,
}

/// `create_session` options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CreateOptions {
    /// A title to start with.
    pub title: Option<String>,
    /// The person opted in to sharing a location.
    pub location_opt_in: bool,
    /// Limits that may only tighten the preset's.
    pub limits: Option<Limits>,
    /// The model the person picked: it replaces the preset's reply model
    /// for this session and is recorded in `session.start`. `None`, or a
    /// blank name, runs the preset's model. The host only carries the name;
    /// whether the caller may use that model is the engine's check.
    pub model: Option<String>,
    /// The UI components the app can draw, and the text telling the model
    /// when to use each (`docs/components.md`): of the preset's display
    /// and ask tools, the session offers only these. Recorded in
    /// `session.start`. `None`: the preset's, as listed. A catalog is
    /// taken from a first-party app only.
    pub components: Option<harness_core::components::Components>,
    /// `Some(false)` turns memory off for this session: no block, no
    /// memory tools, no `memory` event, and `session.start` records
    /// `memory_off` so a restart keeps it (rule MEM-08.1).
    pub memory: Option<bool>,
}

/// `list_sessions` filter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionFilter {
    /// Archived or not; `None` for both.
    pub archived: Option<bool>,
    /// One preset only.
    pub preset: Option<PresetId>,
    /// Title contains this (case-insensitive).
    pub text: Option<String>,
    /// From a previous page.
    pub cursor: Option<String>,
    /// Page size; 0 means 50.
    pub limit: u32,
    /// One class only. Helpers (class `delegated`) are listed only when
    /// this names their class.
    pub class: Option<SessionClass>,
    /// Only interactive sessions a restart interrupted: the last turn
    /// ended `interrupted` and none came since. At most 10 a page.
    pub interrupted: bool,
}

/// A page of results.
#[derive(Clone, Debug, PartialEq)]
pub struct Page<T> {
    /// The items.
    pub items: Vec<T>,
    /// The next page's cursor.
    pub next: Option<String>,
}

/// A registry row as callers see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionSummary {
    /// The session.
    pub id: SessionId,
    /// Its owner app.
    pub app: AppId,
    /// Its class.
    pub class: SessionClass,
    /// Its preset.
    pub preset: PresetRef,
    /// Its title.
    pub title: Option<String>,
    /// Active, awaiting client or failed.
    pub status: Status,
    /// Archived.
    pub archived: bool,
    /// For a fork: the parent and the seq it forked at.
    pub forked_from: Option<(SessionId, Seq)>,
    /// Created.
    pub created_at: Millis,
    /// Last written.
    pub updated_at: Millis,
    /// Its last seq (0 when not loaded since the host started).
    pub last_seq: Seq,
    /// The model picked for it at creation; `None` when it runs on its
    /// preset's model.
    pub model: Option<String>,
    /// For a helper: the session and call that delegated to it.
    pub parent: Option<ParentRef>,
    /// Set in a list of interrupted sessions.
    pub interrupted: bool,
    /// Set in that list when its last two turns were both interrupted and
    /// the later one continued the earlier.
    pub repeated: bool,
}

/// `open_session`: the summary and what is pending.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionSnapshot {
    /// The summary.
    pub summary: SessionSummary,
    /// The open turn.
    pub turn_open: Option<TurnId>,
    /// Pending approvals.
    pub approvals: Vec<ApprovalId>,
    /// Open questions.
    pub questions: Vec<QuestionId>,
    /// Client calls waiting for their app.
    pub awaiting_client: Vec<CallId>,
}

/// Where to fork.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForkPoint {
    /// Just before this turn started.
    BeforeTurn(TurnId),
    /// Right after this turn ended.
    AfterTurn(TurnId),
}

/// What `send` carries.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    /// The message.
    pub content: Vec<Block>,
    /// The app's own reference, echoed in audit records.
    pub client_ref: Option<String>,
    /// For a message that holds a component action: the token the window
    /// minted when the person acted (`MemoryHost::component_action`).
    pub user_action: Option<UserActionToken>,
    /// The person asked to include their screen. Honoured only from the
    /// session's own first-party app or the shell (`docs/kits-senses.md`).
    pub screen: bool,
}

/// What a prepared glance will add, for the quick-ask panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlancePreview {
    /// The next flagged input will carry it.
    pub included: bool,
    /// The app's name.
    pub app: String,
    /// The window's title; empty for an excluded app.
    pub window: String,
    /// When not included: a skip reason or a failure code.
    pub reason: Option<String>,
}

/// `send`'s answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accepted {
    /// The input waits in the inbox behind a running turn.
    pub queued: bool,
}

/// The most a message's content (`send`), an answer (`answer_question`, a
/// worded `decide_approval`) or a client error (`client_tool_result`) may
/// take as JSON, in bytes: 8 MiB, half the longest line the session
/// log reads back (`harness_log::LINE_MAX`), so the event that carries it
/// always fits. More is `InvalidInput`.
pub const MESSAGE_MAX: usize = harness_log::LINE_MAX / 2;

/// `answer_question`'s input.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnswerInput {
    /// Chosen option ids.
    pub selected: Vec<String>,
    /// Free text.
    pub text: Option<String>,
    /// The person skipped the question.
    pub skipped: bool,
}

/// What an app reports for its client tool call.
#[derive(Clone, Debug, PartialEq)]
pub enum ClientOutcome {
    /// It worked.
    Ok(Vec<Block>),
    /// It failed, readably.
    Error(ErrorInfo, Vec<Block>),
}

/// `purge`'s report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PurgeReport {
    /// Sessions deleted.
    pub sessions: u64,
    /// Events deleted.
    pub events: u64,
    /// Blobs deleted.
    pub blobs: u64,
}

/// A preset as listed.
#[derive(Clone, Debug, PartialEq)]
pub struct PresetSummary {
    /// Id and latest version.
    pub reference: PresetRef,
    /// The app that owns it; `None` for built-ins.
    pub owner: Option<AppId>,
    /// Its name.
    pub name: String,
    /// What validation found; errors mean it cannot be used.
    pub diagnostics: Vec<Diagnostic>,
}

/// A preset as stored.
#[derive(Clone, Debug)]
pub struct StoredPreset {
    /// Id and version.
    pub reference: PresetRef,
    /// The owner app; `None` for built-ins.
    pub owner: Option<AppId>,
    /// The TOML text.
    pub text: String,
    /// The parsed form, when valid.
    pub preset: Option<harness_preset::Preset>,
    /// Diagnostics.
    pub diagnostics: Vec<Diagnostic>,
}

/// An artifact version: metadata from the log, body from the blob store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtifactVersion {
    /// The `artifact` event.
    pub meta: ArtifactEvent,
    /// The body.
    pub bytes: Vec<u8>,
}

/// One audit record: every tool call, result and approval, for Activity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditRecord {
    /// The session.
    pub session: SessionId,
    /// Its owner app.
    pub app: AppId,
    /// The event's seq (0 for a dropped late result).
    pub seq: Seq,
    /// When.
    pub at: Millis,
    /// The event type, or `tool.result.late`.
    pub kind: String,
    /// The call, if any.
    pub call: Option<CallId>,
    /// The tool, outcome or decision, in words.
    pub detail: String,
}

/// Host settings.
#[derive(Clone)]
pub struct HostConfig {
    /// The most an app's preset may allow.
    pub ceiling: Ceiling,
    /// Limits per session, across its turns.
    pub session_limits: Limits,
    /// Limits per app, across its sessions.
    pub app_limits: Limits,
    /// Engine tools; a preset offers those it names.
    pub tools: Vec<Arc<dyn Tool>>,
    /// Each subscriber's live queue.
    pub subscriber_queue: usize,
    /// How often the watchdog looks, in milliseconds.
    pub watchdog_ms: u64,
    /// The hardware profile sessions run under.
    pub profile: Option<Profile>,
    /// The host's own deny rules, for every app: read before the preset's
    /// and the person's.
    pub deny: Vec<harness_core::access::DenyRule>,
    /// Whether new sessions record the start fields of schema revision 4:
    /// `outside_frame` (their requests frame outside content) and
    /// `policy` (the preset's policy at creation). True for every host; a
    /// re-run of a log written before them turns it off to write that
    /// log again.
    pub start_fields: bool,
}
