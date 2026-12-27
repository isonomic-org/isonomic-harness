// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session state machine: construction, inputs, turns, continue and
//! the title step. Steps and the model are in `steps.rs`, stopping and
//! recovery in `stop.rs`, tool calls in `tools.rs`, the turn, phase and
//! step state in `machine/state.rs`.

use crate::*;
use harness_log::history::heuristic_title;
use harness_log::view::HistoryView;
use harness_policy::Flags;
use harness_preset::TitlePath;
use harness_tools::ClientCalls;
use std::collections::{BTreeMap, VecDeque};

mod pending;
mod state;

pub(crate) use state::{view_options, Phase, Step, Turn, Waiting};

/// A session with no turn open and no input for this long drops its
/// view on the next tick and builds it again before the next input.
pub const VIEW_IDLE_MS: u64 = 600_000;

/// One session's loop. See the crate docs.
pub struct Session {
    /// The model history, kept in step with `events`.
    pub(crate) view: HistoryView,
    /// The view was dropped while the session was idle.
    pub(crate) view_idle: bool,
    /// When the last input other than a tick was taken.
    pub(crate) last_input: Millis,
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
    pub(crate) inbox: VecDeque<(Vec<Block>, Option<RequestContext>, Option<Placed>)>,
    /// A claim is running, and one asked for meanwhile is to follow it.
    pub(crate) claiming: bool,
    pub(crate) claim_again: bool,
    pub(crate) titled: bool,
    pub(crate) failed: bool,
    pub(crate) client: ClientCalls,
    pub(crate) client_gone: bool,
    pub(crate) out: Vec<Output>,
    /// A tool list taken while a turn was open, for the next turn.
    pub(crate) pending_tools: Option<(Vec<ToolSpec>, Option<pending::Found>)>,
    /// The person asked for a compaction: the next reply step's plan makes
    /// it and clears the mark.
    pub(crate) compact_mark: bool,
    /// The captures that listen, or whose text is not yet typed.
    pub(crate) captures: Vec<crate::capture::Capture>,
}

impl Session {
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
        s.last_input = now;
        s.emit(None, Event::SessionStart(start));
        let text = s.preset_prompt();
        s.emit_preset_prompt(text);
        let out = std::mem::take(&mut s.out);
        (s, out)
    }

    /// The preset's system prompt for the tools offered now, then the
    /// app's component catalog while a display or ask tool is offered,
    /// then the skill catalog when the session has one.
    pub(crate) fn preset_prompt(&self) -> String {
        let cfg = &self.cfg;
        let tools = !cfg.tools.is_empty();
        let mut text = cfg
            .preset
            .system_prompt_with(tools, cfg.left_out_line.as_deref());
        for section in [cfg.catalog(), cfg.skills.as_deref()].into_iter().flatten() {
            text.push_str(if text.is_empty() { "" } else { "\n\n" });
            text.push_str(section);
        }
        text
    }

    pub(crate) fn emit_preset_prompt(&mut self, text: String) {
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
        s.last_input = now;
        s.emit(None, Event::SessionStart(start));
        s.emit(None, Event::Forked(forked));
        let out = std::mem::take(&mut s.out);
        (s, out)
    }

    /// Resume from a resolved history. An interrupted turn is sealed,
    /// unless it waits only on a question: that one still waits.
    pub fn resume(
        cfg: Config,
        id: SessionId,
        events: Vec<SessionEvent>,
        now: Millis,
    ) -> (Self, Vec<Output>) {
        let (app, cfg) = from_log(cfg, &id, &events);
        let mut s = Self::resume_state(cfg, id, app, events);
        s.now = now;
        s.last_input = now;
        s.seal_captures();
        if !s.keep_waiting_question() {
            s.seal_interrupted(None);
        }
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
        s.seal_captures();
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

    /// The model history the session keeps, `None` while it is dropped
    /// for idleness (it is built again before the next input).
    pub fn view(&self) -> Option<&HistoryView> {
        (!self.view_idle).then_some(&self.view)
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
        if !matches!(input, Input::Tick) {
            self.last_input = self.now;
            self.wake_view();
        }
        // A waiting retry whose time has come goes first.
        if !matches!(input, Input::Cancel | Input::Fail(_)) {
            self.wake_retry();
        }
        match input {
            Input::User {
                content,
                context,
                memory,
            } => {
                if self.turn.is_some() && self.inbox.len() >= runtime::INBOX_MAX {
                    self.out.push(Output::Refused(Refusal::Busy));
                    return std::mem::take(&mut self.out);
                }
                self.inbox.push_back((content, context, memory));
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
            Input::Tools(specs) => self.take_tools(specs, None),
            Input::Offer {
                tools,
                findable,
                left_out_line,
            } => self.take_tools(tools, Some((findable, left_out_line))),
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
            Input::Compact => self.compact(),
            Input::Tick => {
                self.tick();
                self.tick_captures();
                self.idle_view();
            }
            Input::ToolProgress { call, text } => self.tool_progress(call, text),
            Input::Capture(c) => self.capture(c),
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
        let turn = self.turn.as_ref().map(|t| t.id.clone());
        self.write(turn, step, event)
    }

    /// Write an event that belongs to no turn, also while one is open.
    pub(crate) fn emit_apart(&mut self, event: Event) {
        self.write(None, None, event);
    }

    fn write(&mut self, turn: Option<TurnId>, step: Option<StepId>, event: Event) -> Seq {
        self.seq += 1;
        let e = SessionEvent {
            session: self.id.clone(),
            seq: self.seq,
            at: self.now,
            turn,
            step,
            event,
        };
        self.events.push(e.clone());
        self.apply_view(&e);
        self.out.push(Output::Event(e));
        self.seq
    }

    /// The view takes an event just written; one it could not place, or
    /// a dropped view, is built again from the log.
    fn apply_view(&mut self, e: &SessionEvent) {
        if self.view_idle {
            return self.wake_view();
        }
        self.view.apply(e);
        if self.view.damaged() {
            self.rebuild_view();
        }
    }

    /// The view again from the log.
    pub(crate) fn rebuild_view(&mut self) {
        let options = view_options(&self.cfg);
        let view = HistoryView::from_log(&self.events, options.clone());
        self.view = view.unwrap_or_else(|_| HistoryView::new(self.id.clone(), options));
        self.view_idle = false;
    }

    fn wake_view(&mut self) {
        if self.view_idle {
            self.rebuild_view();
        }
    }

    /// Drops the view of a session idle for `VIEW_IDLE_MS`.
    fn idle_view(&mut self) {
        let idle = self.now.saturating_sub(self.last_input) >= VIEW_IDLE_MS;
        if idle && self.turn.is_none() && !self.view_idle {
            self.view = HistoryView::new(self.id.clone(), view_options(&self.cfg));
            self.view_idle = true;
        }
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
        self.apply_pending_tools();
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
        let Some((content, context, memory)) = self.inbox.pop_front() else {
            self.out.push(Output::Idle);
            return;
        };
        let id = TurnId::new(self.next_id("trn"));
        self.turn = Some(Turn::open(id.clone(), self.now, None));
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
        self.emit_context(context, memory);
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
                self.turn = Some(Turn::open(id, self.now, Some(seq)));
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
            Event::TurnEnd(t) => Some((e.turn.clone(), t)),
            _ => None,
        });
        let Some((turn, end)) = last_turn else {
            return Err("There is no reply to continue.");
        };
        if end.stop == TurnStop::Refused {
            return Err("A refusal cannot be continued.");
        }
        let code = end.error.as_ref().map(|e| e.code.as_str());
        if code == Some(runtime::errors::LOOP_REPEATED_TEXT) {
            return Err("The reply was stopped because it repeated itself.");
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
                        return Err("There is no partial reply to continue.");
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
        // However the wrap-up reply went, the turn ends with its budget.
        let (stop, reason, error, budget) = match t.wrap_up.take() {
            Some(hit) => {
                let reason = crate::wrap_up::budget_reason(&hit);
                (TurnStop::Budget, Some(reason), None, Some(hit))
            }
            None => (stop, reason, error, budget),
        };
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
                            max_output_tokens: runtime::TITLE_TOKENS,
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
