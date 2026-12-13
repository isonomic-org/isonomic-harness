// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isonomic Harness loop: one session's turn and step driver.
//!
//! The loop is **sans-IO**. [`Session::handle`] takes the time and one
//! [`Input`] and returns [`Output`]s: events to persist (then publish),
//! live deltas, model requests to make, tools to run. The host does every
//! await; the loop never names a runtime, so it compiles anywhere,
//! WebAssembly included.
//!
//! Guarantees:
//!
//! - Every model request is built from the log with
//!   `harness_log::history::request_for` right after its `step.start` is
//!   written, so replaying the log rebuilds it byte for byte.
//! - Cancel works at every await point: a cancelled reply is sealed with its
//!   partial text, the attempt is recorded, and every outstanding call gets
//!   a result.
//! - Refusals, errors and failed attempts are recorded as `attempt`s and
//!   never reach history.

mod ask;
mod client_status;
mod context;
mod decide;
mod display;
mod gates;
mod machine;
mod memory;
mod resolve;
mod steps;
mod stop;
mod stream;
mod subagent;
mod title;
mod tools;
mod widgets;

pub use ask::{ASK_INVALID, ASK_IN_WORDS};
pub use display::{SHOWN, SHOWN_AS_TEXT};
pub use gates::BATCH_MAX;
pub use harness_core::components::{ASK_LIMIT, DISPLAY_LIMIT};
pub use widgets::{FIND_WIDGET, WIDGET_BYTES, WIDGET_UNKNOWN};

pub use context::{context_text, long_date};
pub use harness_policy::memory::MemoryAccess;
pub use machine::Session;
pub use memory::{more_line, Placed};
pub use subagent::{
    check_delegation, Activation, Delegation, DelegationError, FakeActivation, MAX_DEPTH,
};
pub use tools::MAX_STEP_CALLS;

use harness_core::access::{Access, GrantAnswer};
use harness_core::components::{self, Components};
use harness_core::*;
use harness_log::ModelEvent;
use harness_policy::Limits;
use harness_preset::Preset;
use harness_tools::{ToolDone, ToolOutput};

/// What one session runs with.
#[derive(Clone, Debug)]
pub struct Config {
    /// The preset.
    pub preset: Preset,
    /// The hardware profile.
    pub profile: Option<Profile>,
    /// Tools offered: the preset's engine tools and the owner app's client
    /// tools, as the host's registry resolved them, then the preset's
    /// display tools where the model is capable (`offer_display`). Of the
    /// app's ask tools, only those the preset lists, under the same gate
    /// (`offer_asks`).
    pub tools: Vec<ToolSpec>,
    /// Every ask tool the owner app registered, offered or not, so a
    /// change of model can offer them again.
    pub asks: Vec<ToolSpec>,
    /// Per-turn limits (the preset's, tightened by the app).
    pub limits: Limits,
    /// Retries for transient model errors, inside one step.
    pub max_retries: u32,
    /// Tool output over this many bytes keeps head and tail.
    pub max_tool_output: usize,
    /// The context size, in tokens, of the model the session runs on, when
    /// the host knows it, picked or the preset's own. The preset's
    /// compaction budget is an upper bound; the model's real window may be
    /// smaller.
    pub context_tokens: Option<u64>,
    /// Whether the session's model calls tools, as the host's model caps
    /// say. A model that does not is offered no display tools.
    pub calls_tools: bool,
    /// The skill catalog (`docs/skills.md`): the last section of the
    /// system prompt while the session offers skills, `None` otherwise.
    /// The host builds it once, when the session starts.
    pub skills: Option<String>,
    /// What the session may do with memory, when it has memory: the loop
    /// checks a change against it before asking (the host checks again
    /// when the tool runs).
    pub memory: Option<MemoryAccess>,
    /// The UI components the app offered at creation (`session.start`'s
    /// `components`, `docs/components.md`): of the preset's display and
    /// ask tools, only these are offered, and the catalog joins the system
    /// prompt while one is. `None`: the preset's, as listed.
    pub components: Option<Components>,
}

/// A picked model's name as it is recorded: trimmed, and `None` when blank.
pub fn picked_model(name: Option<&str>) -> Option<String> {
    name.map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_owned)
}

impl Config {
    /// A config from a preset with its own limits and the toolkit defaults.
    pub fn new(preset: Preset, profile: Option<Profile>, tools: Vec<ToolSpec>) -> Self {
        let limits = preset.limits;
        let mut cfg = Self {
            preset,
            profile,
            tools,
            asks: Vec::new(),
            limits,
            max_retries: 2,
            max_tool_output: 65_536,
            context_tokens: None,
            calls_tools: true,
            skills: None,
            memory: None,
            components: None,
        };
        cfg.offer_asks();
        cfg.offer_display();
        cfg
    }

    /// The offered tools changed: take `specs` as the registry resolved
    /// them, then offer ask and display tools as the preset allows.
    pub fn set_tools(&mut self, specs: Vec<ToolSpec>) {
        self.tools = specs;
        self.asks.clear();
        self.offer_asks();
        self.offer_display();
    }

    /// Keep, of the ask tools the app registered, the ones `ask_tools`
    /// allows for this profile and model, and none when the model does not
    /// call tools. They sit after the other tools and before the display
    /// tools, in the preset's order. An ask tool is a client tool named by
    /// a known ask spec (`docs/ask.md`); `ask_user` is not one. Each is
    /// offered and run as `ask_tool_spec` gives it, whatever description,
    /// schema, effects or concurrency the app registered under that name.
    pub fn offer_asks(&mut self) {
        let (asks, rest): (Vec<ToolSpec>, Vec<ToolSpec>) = std::mem::take(&mut self.tools)
            .into_iter()
            .partition(ask::is_ask);
        self.tools = rest;
        for a in asks.iter().filter_map(ask::canonical) {
            match self.asks.iter_mut().find(|t| t.name == a.name) {
                Some(held) => *held = a,
                None => self.asks.push(a),
            }
        }
        if !self.calls_tools {
            return;
        }
        let model = self.preset.model.id.clone();
        let listed = self.preset.ask_tools(self.profile.as_ref(), &model);
        let app = self.components.as_ref().map(|c| c.ask.as_slice());
        let allowed = components::offered(&listed, app);
        let keep = allowed
            .iter()
            .filter_map(|name| self.asks.iter().find(|a| &a.name == name));
        let keep: Vec<ToolSpec> = keep.cloned().collect();
        let at = self.tools.iter().position(|t| t.kind == ToolKind::Display);
        let at = at.unwrap_or(self.tools.len());
        self.tools.splice(at..at, keep);
    }

    /// Put the preset's display tools after the other tools, as
    /// `display_tools` allows them for this profile and model, in place of
    /// any offered before, and none when the model does not call tools. A
    /// display name another tool already has is not offered twice. When
    /// the app offered components, only those of them.
    pub fn offer_display(&mut self) {
        self.tools.retain(|t| t.kind != ToolKind::Display);
        if !self.calls_tools {
            return;
        }
        let model = self.preset.model.id.clone();
        let app = self.components.as_ref().map(|c| c.show.as_slice());
        for spec in self.preset.display_tools(self.profile.as_ref(), &model) {
            let drawn = app.is_none_or(|a| a.contains(&spec.name));
            if drawn && !self.tools.iter().any(|t| t.name == spec.name) {
                self.tools.push(spec);
            }
        }
    }

    /// The config with whether the model calls tools, from the host's
    /// model caps: one that does not is offered no display tools.
    pub fn with_tool_calls(mut self, calls_tools: bool) -> Self {
        if calls_tools != self.calls_tools {
            self.calls_tools = calls_tools;
            self.offer_asks();
            self.offer_display();
        }
        self
    }

    /// The config with the components the app offered (`session.start`'s
    /// `components`), offering display and ask tools again.
    pub fn with_components(mut self, offered: Option<Components>) -> Self {
        if offered != self.components {
            self.components = offered;
            self.offer_asks();
            self.offer_display();
        }
        self
    }

    /// The catalog text for the system prompt: the app's, while the
    /// session offers a display or an ask tool; `None` otherwise.
    pub fn catalog(&self) -> Option<&str> {
        let offers = self
            .tools
            .iter()
            .any(|t| t.kind == ToolKind::Display || ask::is_ask(t));
        let text = self.components.as_ref().and_then(Components::catalog_text);
        text.filter(|_| offers)
    }

    /// The config with the model's context size (0 means unknown).
    pub fn with_context(mut self, tokens: u64) -> Self {
        self.context_tokens = (tokens > 0).then_some(tokens);
        self
    }

    /// What a request may hold before compaction: the preset's budget, and
    /// no more than the model's context less room for the reply (the output
    /// limit, or half the context when the limit is larger than that).
    pub fn compaction_budget(&self) -> u64 {
        let preset = self.preset.compaction.budget_tokens;
        self.window_tokens().map_or(preset, |w| preset.min(w))
    }

    /// The most a request may hold on the session's model: its context
    /// less room for the reply. `None` when the context is not known. The
    /// budget is soft; this is hard, and no request goes out over it.
    pub fn window_tokens(&self) -> Option<u64> {
        self.context_tokens.map(|c| c - self.reply_tokens())
    }

    /// Room kept in the context for a reply: the output limit, or half the
    /// context when the limit is larger than that.
    pub fn reply_tokens(&self) -> u64 {
        let limit = u64::from(self.preset.model.max_output_tokens);
        self.context_tokens.map_or(limit, |c| limit.min(c / 2))
    }

    /// The config with the session's picked model, if any, in place of the
    /// preset's reply model (`session.start`'s `model`). A blank name is no
    /// pick.
    pub fn with_model(mut self, model: Option<&str>) -> Self {
        if let Some(m) = picked_model(model) {
            self.preset.model.id = m;
            self.offer_asks();
            self.offer_display();
        }
        self
    }
}

/// One input to the loop.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// The person sent input. `context` is what the engine knows (local
    /// date, time zone, language, and a location only when the person opted
    /// in); the context link applies the preset's settings to it.
    User {
        /// The message.
        content: Vec<Block>,
        /// The request context.
        context: Option<RequestContext>,
        /// The memory the host placed for the turn, recorded on its
        /// context record by reference; `None` for a session without
        /// memory.
        memory: Option<Placed>,
    },
    /// Continue the sealed partial reply of the last turn.
    Continue,
    /// Stop the current turn.
    Cancel,
    /// A budget kept by the host (per session or per app) ran out.
    BudgetStop(BudgetHit),
    /// The host's watchdog or executor found a fault: seal the turn as
    /// failed, write `session.status(failed)`, take no more input.
    Fail(ErrorInfo),
    /// A streamed event for a step's request. One for a step that is no
    /// longer the running one (a stream that outlived a cancel) is dropped.
    Model {
        /// The step whose request streamed it.
        step: StepId,
        /// The event.
        event: ModelEvent,
    },
    /// A step's request failed. Dropped, as a streamed event is, when the
    /// step is no longer the running one.
    ModelError {
        /// The step whose request failed.
        step: StepId,
        /// The failure.
        error: ErrorInfo,
    },
    /// A tool finished, or asks the person.
    Tool {
        /// The call.
        call: CallId,
        /// Its output.
        output: ToolOutput,
    },
    /// An approval was decided. The host has checked who decided and their
    /// user-action token.
    Decision(ApprovalDecision),
    /// The host resolved a kit call ([`Output::Resolve`]): the access and
    /// the grant check's answer, or the failure that is the call's result.
    Resolved {
        /// The call.
        call: CallId,
        /// What resolving and the grant check said.
        result: Result<(Access, GrantAnswer), ToolDone>,
    },
    /// A question was answered.
    Answer(Answer),
    /// The owner app disconnected.
    ClientGone,
    /// The owner app reconnected.
    ClientBack,
    /// The tool set changed (a client registered tools).
    Tools(Vec<ToolSpec>),
    /// The person renamed the session.
    Rename(String),
    /// Check deadlines: approvals and client calls.
    Tick,
    /// Output of a running call so far, for the live channel only
    /// (`tool_output` deltas); refused once the call is not running.
    ToolProgress {
        /// The call.
        call: CallId,
        /// The appended output.
        text: String,
    },
}

/// One output of the loop.
#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    /// Persist, then publish.
    Event(SessionEvent),
    /// Publish on the lossy live channel; never stored.
    Delta(LiveDelta),
    /// Make this request; stream its events back as [`Input::Model`].
    Request {
        /// The step.
        step: StepId,
        /// The request, exactly as replay rebuilds it.
        request: harness_log::ModelRequest,
    },
    /// Abandon the step's request.
    CancelRequest(StepId),
    /// Run this call: an engine tool in the host, a client tool in the app.
    RunTool {
        /// The call as recorded.
        call: ToolCall,
        /// Its tool.
        spec: ToolSpec,
    },
    /// Resolve a kit call (its spec has a scope) before policy judges it:
    /// ask the tool for its access and the grants for the tool's act on
    /// that scope, then answer with [`Input::Resolved`].
    Resolve {
        /// The call as recorded.
        call: ToolCall,
        /// Its tool.
        spec: ToolSpec,
    },
    /// Abandon a running call.
    CancelTool(CallId),
    /// An input could not be taken; nothing was written.
    Refused(Refusal),
    /// The turn closed and nothing more is owed.
    Idle,
}

/// Why an input was not taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A turn is running.
    Busy,
    /// Nothing is running.
    NotRunning,
    /// Continue is not possible: the reason, for the person.
    ContinueRefused(String),
    /// The session failed and takes no more input.
    SessionFailed,
    /// No such approval, question or call is open.
    NotOpen,
}

/// What a link sees before a step.
#[derive(Clone, Debug, PartialEq)]
pub struct StepInfo {
    /// The turn.
    pub turn: TurnId,
    /// Reply, title or summary.
    pub purpose: Purpose,
    /// The first step of its turn.
    pub first: bool,
    /// The turn's user input, for the first step.
    pub input: Vec<Block>,
}

/// A link's verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// Go on.
    Pass,
    /// Stop here, with a reason the model or person can read.
    Deny(String),
}

/// A link's verdict on a finished call.
// Made once per call and matched at once: the size of a result is no cost.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum PostTool {
    /// Record the result as is.
    Pass,
    /// Record this result instead (a redaction, say).
    Replace(harness_tools::ToolDone),
}

/// One link of the interception chain. Every method has a passing default.
/// The chain runs in order; the first link that decides wins.
///
/// - `pre_step` denying the first step rejects the input: the turn closes
///   with no step. Denying a later step fails the turn.
/// - `request` sees the exact request and may deny it.
/// - `pre_tool` denying a call gives the model a readable reason.
/// - `post_tool` may replace a result before it is recorded.
/// - `turn_stopping` may fail a turn that is about to close.
pub trait Interceptor: Send {
    /// Before a step starts.
    fn pre_step(&mut self, _step: &StepInfo) -> Link {
        Link::Pass
    }
    /// Before a request is made.
    fn request(&mut self, _request: &harness_log::ModelRequest) -> Link {
        Link::Pass
    }
    /// Before a call runs (after policy allowed it).
    fn pre_tool(&mut self, _call: &ToolCall) -> Link {
        Link::Pass
    }
    /// After a call finished, before its result is recorded.
    fn post_tool(&mut self, _call: &ToolCall, _done: &harness_tools::ToolDone) -> PostTool {
        PostTool::Pass
    }
    /// Before a turn closes as done.
    fn turn_stopping(&mut self, _turn: &TurnId) -> Link {
        Link::Pass
    }
}
