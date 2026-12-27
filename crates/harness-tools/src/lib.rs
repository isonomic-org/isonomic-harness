// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isonomic Harness tools.
//!
//! A tool has a name, a JSON Schema input, a concurrency class, declared
//! effects and a kind: **engine** (runs in the host), **client** (run by the
//! app that registered it) or **cell** (refused until Milestone 6).
//!
//! - [`Tool`]: what an engine tool implements.
//! - [`Kit`]: a set of engine tools with a lifecycle, registered once.
//! - [`Registry`]: the tools one session may call.
//! - [`guard`]: checks a call's input before anything runs.
//! - [`plan_batches`]: which calls run together.
//! - [`ClientCalls`]: client calls whose app may go away.
//!
//! Failures are structured results the model can read ([`ToolDone`]).

pub mod ask;
mod batch;
mod caught;
mod client;
mod coerce;
pub mod contract;
pub mod deadline;
pub mod find;
mod guard;
mod kit;
mod output;
pub mod parts;
mod registry;
pub mod repair;
pub mod results;

pub use ask::{admit_form, check_answer, AskField, AskForm, AskKind, AskReply, Asker};
pub use batch::plan_batches;
pub use caught::{call_caught, panicked};
pub use client::ClientCalls;
pub use coerce::coerce;
pub use guard::{
    field_names, guard, schema_field_names, with_fields, GuardFailure, DEPTH_MAX, NODES_MAX,
};
pub use kit::Kit;
pub use output::{kept_text, limit_kept, limit_output, QuestionSpec, ToolDone, ToolOutput};
pub use registry::{client_name_ok, reserved, Entry, Handler, Place, Registry, RegistryError};
pub use repair::{
    hint, parse_input, repair_name, text_calls, without_calls, InputText, LiveReply, LiveText,
    TextCall,
};
pub use results::{KeptError, MemoryResults, ResultRead, ResultStore};

use harness_core::access::{Access, Subjects};
use harness_core::future::BoxFuture;
use harness_core::offer::KitMember;
use harness_core::*;

/// What an engine tool knows about the call it serves.
#[derive(Clone, Debug)]
pub struct ToolCtx {
    /// The session.
    pub session: SessionId,
    /// The session's owner app.
    pub app: AppId,
    /// The call.
    pub call: CallId,
    /// The time the call started.
    pub now: Millis,
    /// For a delegating tool: the child session to create.
    pub child: Option<SessionId>,
    /// The largest result a kit tool should return, in bytes, from the
    /// capability table; `None` when the session has no kit tools. The
    /// output limit's cut stays the backstop.
    pub result_cap: Option<usize>,
    /// The turn the call belongs to.
    pub turn: Option<TurnId>,
    /// Lets a tool ask the person during the call. `None` when nobody can
    /// be asked.
    pub asker: Option<std::sync::Arc<dyn Asker>>,
    /// A person allowed this very call: it ran after an approval decision
    /// that allowed it. False when it ran unasked.
    pub approved: bool,
}

/// An engine tool.
pub trait Tool: Send + Sync {
    /// How the tool is offered to the model.
    fn spec(&self) -> ToolSpec;

    /// Run the tool. Failures are results, never panics.
    fn call<'a>(&'a self, input: &'a Value, cx: &'a ToolCtx) -> BoxFuture<'a, ToolOutput>;

    /// The call's own deadline in milliseconds. `None` or `Some(0)`: the
    /// default of its kind applies.
    fn timeout_ms(&self, _input: &Value, _cx: &ToolCtx) -> Option<u64> {
        None
    }

    /// Whether a cut result of this tool is kept for `result_read`.
    fn keeps(&self) -> bool {
        false
    }

    /// Whether a new session of `app` is offered this tool at all. A tool
    /// with nothing to work on for that app (no connected apps, say) says
    /// no, so the model is not handed a tool it cannot use. Yes by default.
    fn offered(&self, _app: &AppId) -> bool {
        true
    }

    /// The kit this tool belongs to, for a kit tool. Kit tools are offered
    /// by the preset's `[kits]`, the grants and the capability table, never
    /// by `tools.allow`. `None`, the default, for every other tool.
    fn kit(&self) -> Option<KitMember> {
        None
    }

    /// For a kit tool (a spec with a scope): resolve what the call will
    /// touch before policy judges it, opening it and keeping it open for
    /// the run. A failure is the call's result. `None`, the default, means
    /// the tool has nothing to resolve; a tool with a scope that returns
    /// `None` is refused.
    fn access<'a>(
        &'a self,
        _input: &'a Value,
        _cx: &'a ToolCtx,
    ) -> Option<BoxFuture<'a, Result<Access, ToolDone>>> {
        None
    }

    /// What this call is about, for the person's deny rules: each path,
    /// address or separate command it touches. The default is nothing,
    /// which only a rule with pattern `*` matches.
    fn subjects(&self, _input: &Value, _cx: &ToolCtx) -> Subjects {
        Subjects::Listed(Vec::new())
    }
}
