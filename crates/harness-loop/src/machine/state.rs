// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A session's private state: the open turn, its phase and its step, and
//! the blank and resumed sessions the constructors start from.

use super::Session;
use crate::tools::Calls;
use crate::*;
use harness_core::skills;
use harness_log::view::{HistoryView, ViewOptions};
use harness_policy::{Flags, Meter};
use harness_tools::ClientCalls;
use std::collections::{BTreeMap, VecDeque};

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
    /// A retry waiting for its time.
    pub(crate) waiting: Option<Waiting>,
    /// Context overflows of reply steps since the last reply was done.
    pub(crate) overflow_retries: u32,
    /// The next plan follows an overflow: it compacts to the low-water
    /// mark, and must compact something.
    pub(crate) recover: bool,
    /// The next reply step asks again after an overflow and is not
    /// counted against the step limit.
    pub(crate) free_step: bool,
    /// Replies cut at the output limit with calls, in a row.
    pub(crate) cut_calls: u32,
    /// The step limit this turn reached, once it is on its wrap-up reply:
    /// whatever that reply does, the turn ends with this budget.
    pub(crate) wrap_up: Option<BudgetHit>,
    /// The turn's finished calls.
    pub(crate) repeats: crate::repeat::Record,
    /// Steps in a row whose calls were all refused before they could run.
    pub(crate) strikes: u32,
    /// Denials in a row in this turn.
    pub(crate) breaker: harness_policy::breaker::Breaker,
}

impl Turn {
    /// A turn opened at `now`; `continues` names the partial reply a
    /// continue extends.
    pub(crate) fn open(id: TurnId, now: Millis, continues: Option<Seq>) -> Self {
        Turn {
            id,
            started: now,
            meter: Meter::start(now),
            steps: 0,
            usage: Usage::default(),
            summarized: continues.is_some(),
            continues,
            closed: false,
            phase: Phase::Between,
            waiting: None,
            overflow_retries: 0,
            recover: false,
            free_step: false,
            cut_calls: 0,
            wrap_up: None,
            repeats: Default::default(),
            strikes: 0,
            breaker: Default::default(),
        }
    }
}

/// A retry that waits for its time.
pub(crate) struct Waiting {
    /// The step whose request goes again.
    pub(crate) step: StepId,
    /// When it goes.
    pub(crate) until: Millis,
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
    /// Empty replies of this step so far.
    pub(crate) empties: u32,
    /// The usage the running attempt reported so far (`ModelEvent::Usage`).
    pub(crate) reported: Option<Usage>,
    /// The table estimate of the step's request, which meters a reply
    /// that reports no usage.
    pub(crate) estimate: u64,
    /// The watch on the answer text of a reply step.
    pub(crate) text_watch: crate::repeat_text::Watch,
    /// When the reply was last saved (`assistant.partial`), and what of
    /// it: its save mark (`harness_core::reply_mark`).
    pub(crate) saved: (Millis, (usize, usize)),
    /// One per call taken from the text, the last of `calls`: a quote of
    /// one that could not be read (`calls/text.rs`).
    pub(crate) texted: Vec<Option<String>>,
    /// What of the reply was shown live so far, which is what is saved.
    pub(crate) live: harness_tools::LiveReply,
}

impl Step {
    /// The reply so far given up for a new attempt of the step: its
    /// blocks, taken, and everything read from them cleared, the save
    /// mark with them, so the next save starts from the new reply.
    pub(crate) fn restart(&mut self) -> Vec<Block> {
        self.stream.clear();
        self.calls.clear();
        self.early.clear();
        self.refusal = None;
        self.text_watch = Default::default();
        self.texted.clear();
        self.live = Default::default();
        self.saved.1 = (0, 0);
        std::mem::take(&mut self.blocks)
    }
}

impl Session {
    pub(super) fn blank(cfg: Config, id: SessionId, app: AppId, events: Vec<SessionEvent>) -> Self {
        let view = HistoryView::new(id.clone(), view_options(&cfg));
        Session {
            view,
            view_idle: false,
            notes: None,
            last_input: 0,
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
            cleanup: None,
            titled: false,
            failed: false,
            client: ClientCalls::new(),
            client_gone: false,
            out: Vec::new(),
            pending_tools: None,
            compact_mark: false,
            captures: Vec::new(),
            finishers: crate::capture::standard(),
            notices: Vec::new(),
            queued: VecDeque::new(),
            findings: Vec::new(),
        }
    }

    pub(super) fn resume_state(
        cfg: Config,
        id: SessionId,
        app: AppId,
        events: Vec<SessionEvent>,
    ) -> Self {
        let mut s = Self::blank(cfg, id, app, events);
        s.rebuild_view();
        let mut effects: BTreeMap<CallId, (String, Vec<Effect>)> = BTreeMap::new();
        for e in &s.events {
            if e.session == s.id {
                s.seq = s.seq.max(e.seq);
            }
            crate::flags::from_event(&mut s.flags, &e.event);
            let key = match &e.event {
                Event::TurnStart(_) => "trn",
                Event::StepStart(_) => "stp",
                Event::ToolCall(c) => {
                    effects.insert(c.call.clone(), (c.tool.clone(), c.effects.clone()));
                    crate::stream::seen(&mut s.counters, &c.call);
                    "cal"
                }
                Event::CaptureStart(_) => "cap",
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
                        if r.meta.as_ref().and_then(|m| m.get("injection")).is_some() {
                            crate::guard::found(&mut s.findings, tool);
                        }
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
}

/// The view settings for a session's config.
pub(crate) fn view_options(cfg: &Config) -> ViewOptions {
    let rate = harness_log::tokens::Rate {
        per_kchar: cfg.tokens_per_kchar,
    };
    ViewOptions {
        rate,
        context_tokens: cfg.context_tokens,
    }
}
