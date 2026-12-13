// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session state machine: construction, inputs, turns, continue and
//! the title step. Steps and the model are in `steps.rs`, stopping and
//! recovery in `stop.rs`, tool calls in `tools.rs`.

use crate::context::context_text;
use crate::tools::Calls;
use crate::*;
use harness_core::skills;
use harness_log::history::heuristic_title;
use harness_log::ModelRequest;
use harness_policy::{Flags, Meter};
use harness_preset::TitlePath;
use harness_tools::ClientCalls;
use std::collections::{BTreeMap, VecDeque};

/// One session's loop. See the crate docs.
pub struct Session {
    pub(crate) cfg: Config,
    pub(crate) id: SessionId,
    pub(crate) app: AppId,
    pub(crate) events: Vec<SessionEvent>,
    pub(crate) seq: Seq,
    pub(crate) now: Millis,
    pub(crate) links: Vec<Box<dyn Interceptor>>,
    pub(crate) flags: Flags,
    pub(crate) counters: BTreeMap<&'static str, u32>,
    pub(crate) turn: Option<Turn>,
    pub(crate) inbox: VecDeque<(Vec<Block>, Option<RequestContext>)>,
    /// A claim is running, and one asked for meanwhile is to follow it.
    pub(crate) claiming: bool,
    pub(crate) claim_again: bool,
    pub(crate) titled: bool,
    pub(crate) failed: bool,
    pub(crate) client: ClientCalls,
    pub(crate) client_gone: bool,
    pub(crate) out: Vec<Output>,
}

pub(crate) struct Turn {
    pub(crate) id: TurnId,
    pub(crate) started: Millis,
    pub(crate) meter: Meter,
    pub(crate) steps: u32,
    pub(crate) usage: Usage,
    pub(crate) continues: Option<Seq>,
    pub(crate) summarized: bool,
    pub(crate) closed: bool,
    pub(crate) phase: Phase,
}

// One phase per session: the size difference does not matter.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Phase {
    Between,
    Model(Step),
    Tools(Calls),
}

pub(crate) struct Step {
    pub(crate) id: StepId,
    pub(crate) purpose: Purpose,
    pub(crate) started: Millis,
    pub(crate) request: ModelRequest,
    pub(crate) blocks: Vec<Block>,
    pub(crate) stream: Vec<Chunk>,
    pub(crate) calls: Vec<(String, String)>,
    pub(crate) refusal: Option<String>,
    pub(crate) retry: u32,
    pub(crate) usage: Usage,
    pub(crate) summary: Option<(Vec<TurnId>, u64)>,
    /// Ids minted at a call's first input fragment: its place in the step,
    /// its tool, its id (`stream`).
    pub(crate) early: Vec<(u32, String, CallId)>,
}

impl Session {
    fn blank(cfg: Config, id: SessionId, app: AppId, events: Vec<SessionEvent>) -> Self {
        Session {
            cfg,
            id,
            app,
            events,
            seq: 0,
            now: 0,
            links: Vec::new(),
            flags: Flags::default(),
            counters: BTreeMap::new(),
            turn: None,
            inbox: VecDeque::new(),
            claiming: false,
            claim_again: false,
            titled: false,
            failed: false,
            client: ClientCalls::new(),
            client_gone: false,
            out: Vec::new(),
        }
    }

    /// A new session: `session.start`, then `system(preset)`.
    pub fn create(
        cfg: Config,
        id: SessionId,
        start: SessionStart,
        now: Millis,
    ) -> (Self, Vec<Output>) {
        let start = SessionStart {
            model: picked_model(start.model.as_deref()),
            ..start
        };
        let cfg = cfg.with_model(start.model.as_deref());
        let cfg = cfg.with_components(start.components.clone());
        let mut s = Self::blank(cfg, id, start.app.clone(), Vec::new());
        s.now = now;
        s.emit(None, Event::SessionStart(start));
        let text = s.preset_prompt();
        s.emit_preset_prompt(text);
        let out = std::mem::take(&mut s.out);
        (s, out)
    }

    /// The preset's system prompt for the tools offered now, then the
    /// app's component catalog while a display or ask tool is offered,
    /// then the skill catalog when the session has one.
    fn preset_prompt(&self) -> String {
        let cfg = &self.cfg;
        let mut text = cfg.preset.system_prompt_for(!cfg.tools.is_empty());
        for section in [cfg.catalog(), cfg.skills.as_deref()].into_iter().flatten() {
            text.push_str(if text.is_empty() { "" } else { "\n\n" });
            text.push_str(section);
        }
        text
    }

    fn emit_preset_prompt(&mut self, text: String) {
        self.emit(
            None,
            Event::System(System {
                origin: SystemOrigin::Preset,
                memory: Vec::new(),
                memory_policy: None,
                text,
                context: None,
            }),
        );
    }

    /// The offered tools changed. When that changes the preset's system
    /// prompt (its tools section comes or goes), record the new one; later
    /// requests use the latest `system(preset)`.
    fn set_tools(&mut self, specs: Vec<ToolSpec>) {
        self.cfg.set_tools(specs);
        let current = self.events.iter().rev().find_map(|e| match &e.event {
            Event::System(s) if s.origin == SystemOrigin::Preset => Some(&s.text),
            _ => None,
        });
        let text = self.preset_prompt();
        if current.is_some_and(|c| c != &text) {
            self.emit_preset_prompt(text);
        }
    }

    /// A fork: `parent` is the parent's resolved history through the fork
    /// point; writes `session.start` and `forked`.
    pub fn fork(
        cfg: Config,
        id: SessionId,
        start: SessionStart,
        parent: &[SessionEvent],
        forked: Forked,
        now: Millis,
    ) -> (Self, Vec<Output>) {
        let start = SessionStart {
            model: picked_model(start.model.as_deref()),
            ..start
        };
        let cfg = cfg.with_model(start.model.as_deref());
        let cfg = cfg.with_components(start.components.clone());
        let mut s = Self::resume_state(cfg, id, start.app.clone(), parent.to_vec());
        s.now = now;
        s.emit(None, Event::SessionStart(start));
        s.emit(None, Event::Forked(forked));
        let out = std::mem::take(&mut s.out);
        (s, out)
    }

    /// Resume from a resolved history. An interrupted turn is sealed.
    pub fn resume(
        cfg: Config,
        id: SessionId,
        events: Vec<SessionEvent>,
        now: Millis,
    ) -> (Self, Vec<Output>) {
        let (app, cfg) = from_log(cfg, &id, &events);
        let mut s = Self::resume_state(cfg, id, app, events);
        s.now = now;
        s.seal_interrupted(None);
        // Its client calls were sealed with the turn: no longer awaited.
        s.settle_awaiting();
        let out = std::mem::take(&mut s.out);
        (s, out)
    }

    /// Rebuild a session whose loop faulted (a panic): its open turn is
    /// sealed as failed with `err`, and the session is marked failed.
    pub fn fail(
        cfg: Config,
        id: SessionId,
        events: Vec<SessionEvent>,
        now: Millis,
        err: ErrorInfo,
    ) -> (Self, Vec<Output>) {
        let (app, cfg) = from_log(cfg, &id, &events);
        let mut s = Self::resume_state(cfg, id, app, events);
        s.now = now;
        s.seal_interrupted(Some(err.clone()));
        if !s.failed {
            s.mark_failed(&err);
        }
        let out = std::mem::take(&mut s.out);
        (s, out)
    }

    /// Whether the session failed and takes no more input.
    pub fn failed(&self) -> bool {
        self.failed
    }

    fn resume_state(cfg: Config, id: SessionId, app: AppId, events: Vec<SessionEvent>) -> Self {
        let mut s = Self::blank(cfg, id, app, events);
        let mut effects: BTreeMap<CallId, (String, Vec<Effect>)> = BTreeMap::new();
        for e in &s.events {
            if e.session == s.id {
                s.seq = s.seq.max(e.seq);
            }
            let key = match &e.event {
                Event::TurnStart(_) => "trn",
                Event::StepStart(_) => "stp",
                Event::ToolCall(c) => {
                    effects.insert(c.call.clone(), (c.tool.clone(), c.effects.clone()));
                    crate::stream::seen(&mut s.counters, &c.call);
                    "cal"
                }
                Event::ApprovalRequest(_) => "apv",
                Event::Question(_) => "qst",
                Event::Title(_) => {
                    s.titled = true;
                    continue;
                }
                // A recorded duration is the mark of a call that ran.
                Event::ToolResult(r)
                    if crate::tools::notes_flags(&r.outcome, r.duration_ms.is_some()) =>
                {
                    if let Some((tool, fx)) = effects.get(&r.call) {
                        s.flags.note(fx);
                        s.flags.untrusted |= skills::personal_text(tool, r.meta.as_ref());
                    }
                    continue;
                }
                Event::SessionStatus(st) => {
                    s.failed = st.status == Status::Failed;
                    continue;
                }
                _ => continue,
            };
            *s.counters.entry(key).or_default() += 1;
        }
        s
    }

    /// Add a link to the interception chain.
    pub fn add_link(&mut self, link: Box<dyn Interceptor>) {
        self.links.push(link);
    }

    /// The session's id.
    pub fn id(&self) -> &SessionId {
        &self.id
    }

    /// The resolved history, including this session's events so far.
    pub fn events(&self) -> &[SessionEvent] {
        &self.events
    }

    /// Whether a turn (or a post-turn step) is running.
    pub fn running(&self) -> bool {
        self.turn.is_some()
    }

    /// Handle one input at `now`.
    pub fn handle(&mut self, now: Millis, input: Input) -> Vec<Output> {
        self.now = self.now.max(now);
        if self.failed && !matches!(input, Input::Tick | Input::Rename(_)) {
            return vec![Output::Refused(Refusal::SessionFailed)];
        }
        match input {
            Input::User { content, context } => {
                self.inbox.push_back((content, context));
                if self.turn.is_none() {
                    self.claim();
                }
            }
            Input::Continue => self.continue_turn(),
            Input::Cancel => self.stop(TurnStop::Cancelled, None),
            Input::BudgetStop(hit) => self.stop(TurnStop::Budget, Some(hit)),
            Input::Fail(err) => self.fail_now(err),
            Input::Model { step, event } => self.model_event(&step, event),
            Input::ModelError { step, error } => self.model_error(&step, error),
            Input::Tool { call, output } => self.tool_output(call, output),
            Input::Decision(d) => self.decision(d),
            Input::Resolved { call, result } => self.resolved(call, result),
            Input::Answer(a) => self.answer(a),
            Input::ClientGone => self.client_gone(),
            Input::ClientBack => self.client_back(),
            Input::Tools(specs) => self.set_tools(specs),
            Input::Rename(title) => {
                self.titled = true;
                self.emit(
                    None,
                    Event::Title(Title {
                        title,
                        source: TitleSource::User,
                    }),
                );
            }
            Input::Tick => self.tick(),
            Input::ToolProgress { call, text } => self.tool_progress(call, text),
        }
        std::mem::take(&mut self.out)
    }

    // ----- plumbing -----

    pub(crate) fn next_id(&mut self, key: &'static str) -> String {
        let n = self.counters.entry(key).or_default();
        *n += 1;
        format!("{key}_{n:04}")
    }

    pub(crate) fn emit(&mut self, step: Option<StepId>, event: Event) -> Seq {
        self.seq += 1;
        let e = SessionEvent {
            session: self.id.clone(),
            seq: self.seq,
            at: self.now,
            turn: self.turn.as_ref().map(|t| t.id.clone()),
            step,
            event,
        };
        self.events.push(e.clone());
        self.out.push(Output::Event(e));
        self.seq
    }

    pub(crate) fn link_pre_step(&mut self, info: &StepInfo) -> Link {
        for l in &mut self.links {
            if let Link::Deny(r) = l.pre_step(info) {
                return Link::Deny(r);
            }
        }
        Link::Pass
    }

    // ----- turns -----

    /// Claim the next queued message. A turn that ends as it starts (its
    /// first step refused) claims the next one again from `end_turn`; that
    /// claim is taken here, in a loop, not from inside the one before, so
    /// the stack does not grow with the messages waiting.
    pub(crate) fn claim(&mut self) {
        if self.claiming {
            self.claim_again = true;
            return;
        }
        self.claiming = true;
        loop {
            self.claim_again = false;
            self.claim_one();
            if !self.claim_again {
                break;
            }
        }
        self.claiming = false;
    }

    fn claim_one(&mut self) {
        let Some((content, context)) = self.inbox.pop_front() else {
            self.out.push(Output::Idle);
            return;
        };
        let id = TurnId::new(self.next_id("trn"));
        self.turn = Some(Turn {
            id: id.clone(),
            started: self.now,
            meter: Meter::start(self.now),
            steps: 0,
            usage: Usage::default(),
            continues: None,
            summarized: false,
            closed: false,
            phase: Phase::Between,
        });
        self.emit(
            None,
            Event::TurnStart(TurnStart {
                cause: Cause::User,
                wake: None,
            }),
        );
        self.emit(
            None,
            Event::User(User {
                content: content.clone(),
            }),
        );
        if let Some((text, kept)) = context
            .as_ref()
            .and_then(|c| context_text(&self.cfg.preset.context, c))
        {
            self.emit(
                None,
                Event::System(System {
                    origin: SystemOrigin::Context,
                    memory: Vec::new(),
                    memory_policy: None,
                    text,
                    context: Some(kept),
                }),
            );
        }
        let info = StepInfo {
            turn: id,
            purpose: Purpose::Reply,
            first: true,
            input: content,
        };
        if let Link::Deny(reason) = self.link_pre_step(&info) {
            return self.end_turn(TurnStop::Rejected, Some(reason), None, None);
        }
        self.reply_step();
    }

    fn continue_turn(&mut self) {
        if self.turn.is_some() {
            self.out.push(Output::Refused(Refusal::Busy));
            return;
        }
        match self.continuable() {
            Err(reason) => self
                .out
                .push(Output::Refused(Refusal::ContinueRefused(reason.into()))),
            Ok(seq) => {
                let id = TurnId::new(self.next_id("trn"));
                self.turn = Some(Turn {
                    id,
                    started: self.now,
                    meter: Meter::start(self.now),
                    steps: 0,
                    usage: Usage::default(),
                    continues: Some(seq),
                    summarized: true,
                    closed: false,
                    phase: Phase::Between,
                });
                self.emit(
                    None,
                    Event::TurnStart(TurnStart {
                        cause: Cause::Continue,
                        wake: None,
                    }),
                );
                self.reply_step();
            }
        }
    }

    /// The sealed partial reply that continue would extend.
    fn continuable(&self) -> Result<Seq, &'static str> {
        let last_turn = self.events.iter().rev().find_map(|e| match &e.event {
            Event::TurnEnd(t) => Some((e.turn.clone(), t.stop.clone())),
            _ => None,
        });
        let Some((turn, stop)) = last_turn else {
            return Err("There is no reply to continue.");
        };
        if stop == TurnStop::Refused {
            return Err("A refusal cannot be continued.");
        }
        // Title and summary steps run inside the turn but are not its reply.
        let aside: Vec<&StepId> = self
            .events
            .iter()
            .filter(|e| e.turn == turn)
            .filter_map(|e| match &e.event {
                Event::StepStart(s) if s.purpose != Purpose::Reply => e.step.as_ref(),
                _ => None,
            })
            .collect();
        let mut sealed = None;
        for e in self.events.iter().rev() {
            if e.turn != turn || e.step.as_ref().is_some_and(|s| aside.contains(&s)) {
                continue;
            }
            match &e.event {
                Event::ToolCall(_) | Event::ToolResult(_) => {
                    return Err("The reply ended with tool calls.");
                }
                Event::Assistant(a) if sealed.is_none() => {
                    if !matches!(a.stop, StopReason::Cancelled | StopReason::MaxTokens) {
                        return Err("The reply is complete.");
                    }
                    sealed = Some(e.seq);
                }
                Event::StepStart(s) if sealed.is_some() && s.purpose == Purpose::Reply => break,
                _ => {}
            }
        }
        sealed.ok_or("There is no partial reply to continue.")
    }

    pub(crate) fn end_turn(
        &mut self,
        stop: TurnStop,
        reason: Option<String>,
        error: Option<ErrorInfo>,
        budget: Option<BudgetHit>,
    ) {
        let Some(t) = self.turn.as_mut() else { return };
        t.closed = true;
        t.phase = Phase::Between;
        let end = TurnEnd {
            stop: stop.clone(),
            steps: t.steps,
            duration_ms: self.now.saturating_sub(t.started),
            usage: t.usage,
            reason,
            error,
            budget,
        };
        self.emit(None, Event::TurnEnd(end));
        if stop == TurnStop::Done && !self.titled {
            self.titled = true;
            match self.cfg.preset.title_path(self.cfg.profile.as_ref()) {
                TitlePath::Off => {}
                TitlePath::Heuristic => self.heuristic_title(),
                TitlePath::Model(model) => {
                    let start = StepStart {
                        purpose: Purpose::Title,
                        memory_policy: None,
                        model,
                        params: Params {
                            max_output_tokens: 64,
                            reasoning: Reasoning::Off,
                            options: Default::default(),
                        },
                        tools: None,
                    };
                    return self.start_step(start, None);
                }
            }
        }
        self.turn = None;
        self.claim();
    }

    pub(crate) fn heuristic_title(&mut self) {
        let title = heuristic_title(&self.events);
        if !title.is_empty() {
            self.emit(
                None,
                Event::Title(Title {
                    title,
                    source: TitleSource::Heuristic,
                }),
            );
        }
    }
}

/// The session's own `session.start` in a resolved history.
fn start_of<'a>(id: &SessionId, events: &'a [SessionEvent]) -> Option<&'a SessionStart> {
    events
        .iter()
        .filter(|e| &e.session == id)
        .find_map(|e| match &e.event {
            Event::SessionStart(s) => Some(s),
            _ => None,
        })
}

/// The owner app and the config with the model the log names.
fn from_log(cfg: Config, id: &SessionId, events: &[SessionEvent]) -> (AppId, Config) {
    let start = start_of(id, events);
    let app = start.map_or_else(|| AppId::from(""), |s| s.app.clone());
    let cfg = cfg.with_model(start.and_then(|s| s.model.as_deref()));
    (
        app,
        cfg.with_components(start.and_then(|s| s.components.clone())),
    )
}
