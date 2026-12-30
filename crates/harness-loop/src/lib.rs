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
//! - Every model request is built right after its `step.start` is
//!   written, from the session's `harness_log::view::HistoryView`, whose
//!   requests equal `harness_log::history::request_for`'s, so replaying
//!   the log rebuilds it byte for byte. Debug builds check every request
//!   against `request_for`.
//! - Cancel works at every await point: a cancelled reply is sealed with its
//!   partial text, the attempt is recorded, and every outstanding call gets
//!   a result.
//! - Refusals, errors and failed attempts are recorded as `attempt`s and
//!   never reach history.

mod ask;
mod calls;
mod capture;
mod client_status;
mod compact;
mod context;
mod decide;
mod display;
mod flags;
mod gates;
mod guard;
mod interceptors;
mod io;
mod machine;
mod memory;
pub mod mode;
mod notes;
pub mod notice;
pub mod repeat;
pub mod repeat_text;
mod report;
mod resolve;
mod screen;
mod seal;
mod steps;
mod stop;
mod stream;
mod subagent;
mod title;
mod tools;
mod widgets;
mod wrap_up;

pub use ask::{ASK_DISMISSED, ASK_INVALID, ASK_IN_WORDS};
pub use display::{SHOWN, SHOWN_AS_TEXT};
pub use gates::BATCH_MAX;
pub use harness_core::components::{ASK_LIMIT, DISPLAY_LIMIT};
pub use widgets::{FIND_WIDGET, WIDGET_BYTES, WIDGET_UNKNOWN};

pub use capture::{
    limit_due, outcome_of, CaptureDelta, CaptureInfo, CaptureInput, CapturePhase, CaptureSpec,
    DeliveryReport, Opened, Target, DRAIN_WAIT_MS, FOCUS_WAIT_MS, TAP_MS, TYPING_WAIT_MS,
};
pub use context::{context_text, long_date};
pub use harness_policy::memory::MemoryAccess;
pub use io::{Input, Output, Refusal};
pub use machine::{Session, VIEW_IDLE_MS};
pub use memory::{more_line, Placed, CHANGED_LINE};
pub use report::{ContextKind, ContextReport, Report, StepReport};
pub use subagent::{
    check_delegation, code_of, depth_limit, depth_of, Activation, Delegation, DelegationError,
    FakeActivation, MAX_DEPTH,
};
pub use tools::MAX_STEP_CALLS;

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
    /// Whether the session's model reasons, as the host's model caps say.
    /// A reply step on one that does not asks for no reasoning.
    pub reasons: bool,
    /// The skill catalog (`docs/skills.md`): the last section of the
    /// system prompt while the session offers skills, `None` otherwise.
    /// The host builds it once, when the session starts.
    pub skills: Option<String>,
    /// The line that names the shell and the platform (`docs/kits.md`),
    /// while the session is offered `run_command`; `None` otherwise. The
    /// host builds it once, when the session starts. It is part of the
    /// preset's `system` event, directly before the skill catalog.
    pub shell: Option<String>,
    /// What the session may do with memory, when it has memory: the loop
    /// checks a change against it before asking (the host checks again
    /// when the tool runs).
    pub memory: Option<MemoryAccess>,
    /// The UI components the app offered at creation (`session.start`'s
    /// `components`, `docs/components.md`): of the preset's display and
    /// ask tools, only these are offered, and the catalog joins the system
    /// prompt while one is. `None`: the preset's, as listed.
    pub components: Option<Components>,
    /// Tokens per 1,000 plain characters of the session's model, when
    /// the engine measured it with the model's tokenizer. `None`: the
    /// estimate counts 250.
    pub tokens_per_kchar: Option<u32>,
    /// Tools that passed every offer filter but did not fit, in admission
    /// order: not shown to the model, reachable through `find_tool`.
    pub findable: Vec<ToolSpec>,
    /// Calls of one parallel batch that run at once; with no capability
    /// row, as many as the step may make.
    pub width: usize,
    /// The line naming the findable tools, at the end of the preset's
    /// tools section.
    pub left_out_line: Option<String>,
    /// Whether outside content is framed (the session's start says so):
    /// the system text then ends with `harness_core::frame::FRAME_NOTE`
    /// while a tool that takes in outside content is offered.
    pub outside_frame: bool,
    /// Whether the session's model reads images, as the host's model caps
    /// say. Reply steps record it, and the request keeps image parts.
    pub vision: bool,
    /// The reply model's measured read and write rates in thousandths of
    /// a token a second, for a dictation's clean-up estimate. `None`:
    /// unknown.
    pub polish_rates: Option<(u32, u32)>,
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
            reasons: true,
            skills: None,
            shell: None,
            memory: None,
            components: None,
            tokens_per_kchar: None,
            findable: Vec::new(),
            width: tools::MAX_STEP_CALLS,
            left_out_line: None,
            outside_frame: false,
            vision: false,
            polish_rates: None,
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

    /// The config with whether the model reasons, from the host's model
    /// caps.
    pub fn with_reasoning(mut self, reasons: bool) -> Self {
        self.reasons = reasons;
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

    /// The measured tokens per 1,000 plain characters of the model, if
    /// any (`tokens_per_kchar`).
    pub fn with_rate(mut self, per_kchar: Option<u32>) -> Self {
        self.tokens_per_kchar = per_kchar;
        self
    }

    /// The config for a model that does or does not read images.
    pub fn with_vision(mut self, vision: bool) -> Self {
        self.vision = vision;
        self
    }

    /// What a request may hold before compaction: the preset's budget, and
    /// no more than 85 percent of the window (`budget_after(0)`).
    pub fn compaction_budget(&self) -> u64 {
        self.budget_after(0)
    }

    /// The hard window after `overflows` context overflows in the
    /// session: `window_tokens()` times 100, 85 or 70 percent.
    pub fn window_after(&self, overflows: u32) -> Option<u64> {
        let percent = u64::from(steps::window_percent(overflows));
        self.window_tokens().map(|w| w * percent / 100)
    }

    /// The trigger: the smaller of the preset's budget and 85 percent of
    /// `window_after(overflows)`; the preset's budget alone when the
    /// context is unknown.
    pub fn budget_after(&self, overflows: u32) -> u64 {
        let preset = self.preset.compaction.budget_tokens;
        let window = self.window_after(overflows);
        window.map_or(preset, |w| preset.min(w * 85 / 100))
    }

    /// The low-water mark: 70 percent of `budget_after(overflows)`. A
    /// compaction goes on until the estimate is at or under it.
    pub fn low_water_after(&self, overflows: u32) -> u64 {
        self.budget_after(overflows) * 70 / 100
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
    /// From `pre_tool`: ask the person first, for this reason. A call
    /// policy allows is asked under the autonomy rule; a call the person
    /// already approved goes on. Elsewhere it is a pass.
    Ask(String),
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
