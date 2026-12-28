// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Steps: budgets, links and compaction before each reply step, the
//! request, streamed model events, retries and failures. The end of a
//! model step is in `steps/finish.rs`, cut and empty replies in
//! `steps/cut.rs`, a failed request in `steps/retry.rs`, the compaction
//! settings in `steps/budget.rs`.

use crate::machine::{view_options, Phase, Session, Step};
use crate::wrap_up::budget_reason;
use crate::*;
use harness_compact::{Plan, Probe};
use harness_log::ModelRequest;

mod budget;
mod cut;
mod finish;
mod partial;
mod retry;

pub(crate) use budget::{window_percent, Force};

impl Session {
    /// Start the next reply step: budget, links, compaction, then the request.
    pub(crate) fn reply_step(&mut self) {
        let Some(t) = self.turn.as_ref() else { return };
        // A step that asks again after an overflow, and the wrap-up, are
        // not held to the step limit.
        let mut limits = self.cfg.limits;
        if t.wrap_up.is_some() {
            limits = self.grace_limits();
        } else if t.recover || t.free_step {
            limits.steps = None;
        }
        if let Some(hit) = t.meter.check(&limits, self.now) {
            if !self.wraps_up(&hit) {
                let reason = budget_reason(&hit);
                return self.end_turn(TurnStop::Budget, Some(reason), None, Some(hit));
            }
            self.begin_wrap_up(hit);
        }
        let Some(t) = self.turn.as_ref() else { return };
        let (turn_id, steps, summarized, recover) =
            (t.id.clone(), t.steps, t.summarized, t.recover);
        let continues = t.continues.is_some();
        if steps > 0 {
            let info = StepInfo {
                turn: turn_id.clone(),
                purpose: Purpose::Reply,
                first: false,
                input: Vec::new(),
            };
            if let Link::Deny(reason) = self.link_pre_step(&info) {
                return self.end_turn(TurnStop::Failed, Some(reason), None, None);
            }
        }
        let start = self.reply_start();
        let probe = Probe {
            rate: self.view.options().rate,
            session: self.id.clone(),
            turn: turn_id,
            start: start.clone(),
        };
        if let Some(t) = self.turn.as_mut() {
            // After an overflow the step that asks again is not counted.
            t.free_step |= std::mem::take(&mut t.recover);
        }
        // A continue cannot summarise: what the person asked for waits
        // for the next turn.
        let asked = !continues && std::mem::take(&mut self.compact_mark);
        let force = match (recover, asked) {
            (_, true) => Force::Asked,
            (true, _) => Force::Overflow,
            _ => Force::No,
        };
        let cfg = self.compaction_config(&probe.turn, &start, summarized, force);
        let plan = harness_compact::plan_view(&self.view, &probe, &cfg);
        // Debug builds check the plan against the one made from the log.
        debug_assert_eq!(plan, harness_compact::plan(&self.events, &probe, &cfg));
        match plan {
            // After an overflow a plan that leaves everything as it was
            // would send what the model server refused.
            Plan::Fits { tokens } if recover => {
                return self.too_large(tokens, cfg.window().unwrap_or(0));
            }
            Plan::Fits { .. } => {}
            Plan::Compact(c) => self.compacted(c),
            // Nothing older is left to leave out: do not send it.
            Plan::TooLarge { tokens, window } => return self.too_large(tokens, window),
            Plan::Summarize {
                trim,
                turns,
                tokens_before,
            } => {
                if let Some(t) = self.turn.as_mut() {
                    t.summarized = true;
                    // After an overflow, room is owed until a compaction
                    // is written: the summary may not be kept.
                    t.recover = recover;
                }
                if let Some(c) = trim {
                    self.compacted(c);
                }
                let s = StepStart {
                    purpose: Purpose::Summary,
                    memory_policy: self.summary_memory_policy(),
                    model: start.model.clone(),
                    params: Params {
                        max_output_tokens: harness_compact::SUMMARY_TOKENS,
                        reasoning: Reasoning::Off,
                        options: Default::default(),
                    },
                    tools: None,
                    vision: false,
                };
                return self.start_step(s, Some((turns, tokens_before)));
            }
        }
        if let Some(t) = self.turn.as_mut() {
            if !std::mem::take(&mut t.free_step) && t.wrap_up.is_none() {
                t.steps += 1;
                t.meter.step();
            }
        }
        self.start_step(start, None);
    }

    /// The request cannot fit the window: the turn fails, nothing sent.
    fn too_large(&mut self, tokens: u64, window: u64) {
        // The model server refused what the estimate says fits: a shorter
        // message would not help.
        let reason = match tokens <= window {
            true => retry::OVERFLOW_STOP.to_owned(),
            false => format!(
                "This message is too long for the model: it needs about {tokens} \
                 tokens and the model takes {window}. Shorten it and send it again."
            ),
        };
        let err = ErrorInfo::new(runtime::errors::CONTEXT_TOO_LARGE, reason.clone());
        self.end_turn(TurnStop::Failed, Some(reason), Some(err), None);
    }

    pub(crate) fn reply_start(&self) -> StepStart {
        let last = self.view.last_tools().map(<[ToolSpec]>::to_vec);
        let offered = &self.offered_tools();
        // A helper's grace step, and a dictation's clean-up, offer no tool.
        let cleanup = self.cleanup.as_ref().and_then(|c| self.cleanup_tokens(c));
        let offered = match (self.wrapping_up() && self.helper()) || cleanup.is_some() {
            true => &Vec::new(),
            false => offered,
        };
        let tools = match last {
            Some(prev) if &prev == offered => None,
            None if offered.is_empty() => None,
            _ => Some(offered.clone()),
        };
        let mut params = self.cfg.preset.model.params();
        if !self.cfg.reasons {
            params.reasoning = Reasoning::Off;
        }
        if let Some(most) = cleanup {
            params.reasoning = Reasoning::Off;
            params.max_output_tokens = params.max_output_tokens.min(most);
        }
        if self.wrapping_up() {
            params.reasoning = Reasoning::Off;
            let most = match self.helper() {
                true => crate::wrap_up::GRACE_TOKENS,
                false => runtime::WRAP_UP_TOKENS,
            };
            params.max_output_tokens = params.max_output_tokens.min(most);
        }
        StepStart {
            purpose: Purpose::Reply,
            memory_policy: self.memory_policy(),
            model: self.cfg.preset.model.id.clone(),
            params,
            tools,
            vision: self.cfg.vision,
        }
    }

    pub(crate) fn start_step(&mut self, start: StepStart, summary: Option<(Vec<TurnId>, u64)>) {
        let id = StepId::new(self.next_id("stp"));
        let purpose = start.purpose.clone();
        self.write_notices();
        if purpose == Purpose::Reply {
            self.flush_notices();
        }
        self.emit(Some(id.clone()), Event::StepStart(start.clone()));
        if purpose != Purpose::Title {
            self.report_step(&id, &start);
        }
        let request = match self.step_request(&id) {
            Ok(r) => r,
            Err(err) => return self.fail_step(id, purpose, err),
        };
        let said = crate::interceptors::ask_all(&mut self.links, |l| l.request(&request));
        if let Link::Deny(reason) = crate::interceptors::strict(said) {
            let err = ErrorInfo::new(harness_core::policy_codes::INTERCEPTOR_DENIED, reason);
            return self.fail_step(id, purpose, err);
        }
        let estimate = request.estimate_with(view_options(&self.cfg).rate);
        self.send_request(id.clone(), &purpose, request);
        if let Some(t) = self.turn.as_mut() {
            t.phase = Phase::Model(Step {
                id,
                purpose,
                started: self.now,
                blocks: Vec::new(),
                stream: Vec::new(),
                calls: Vec::new(),
                refusal: None,
                retry: 0,
                usage: Usage::default(),
                summary,
                early: Vec::new(),
                empties: 0,
                reported: None,
                estimate,
                text_watch: Default::default(),
                saved: (self.now, (0, 0)),
                texted: Vec::new(),
                live: Default::default(),
            });
        }
    }

    /// Asks for `request`: a reply or summary step reports its prefix
    /// first.
    pub(crate) fn send_request(&mut self, step: StepId, purpose: &Purpose, request: ModelRequest) {
        if purpose != &Purpose::Title {
            let prefix = self.view.last_report().filter(|r| r.step == step);
            let report = StepReport {
                step: step.clone(),
                prefix: prefix.cloned(),
                input_tokens: None,
                cached_tokens: None,
            };
            self.out.push(Output::Report(Report::Step(report)));
        }
        self.out.push(Output::Request { step, request });
    }

    /// The request of `id`, whose `step.start` is written, from the view.
    /// Debug builds rebuild it from the log as well and fail the step when
    /// the two differ, or when its leading part changed for no known
    /// reason.
    pub(crate) fn step_request(&mut self, id: &StepId) -> Result<ModelRequest, ErrorInfo> {
        let code = runtime::errors::LOOP_HISTORY;
        let request = self
            .view
            .request(id)
            .map_err(|e| ErrorInfo::new(code, e.to_string()))?;
        #[cfg(debug_assertions)]
        {
            use harness_log::history::request_for;
            use harness_log::view::PrefixReason;
            let report = self.view.last_report().filter(|r| &r.step == id);
            if report.is_some_and(|r| r.reasons.contains(&PrefixReason::Unknown)) {
                let text = "The request's leading part changed for no known reason.";
                return Err(ErrorInfo::new(code, text));
            }
            let want =
                request_for(&self.events, id).map_err(|e| ErrorInfo::new(code, e.to_string()))?;
            if want != request && want.bytes() != request.bytes() {
                let text = "The request could not be rebuilt from the log.";
                return Err(ErrorInfo::new(code, text));
            }
        }
        Ok(request)
    }

    /// A step that cannot go on: record it and close the turn.
    fn fail_step(&mut self, id: StepId, purpose: Purpose, err: ErrorInfo) {
        self.emit(
            Some(id.clone()),
            Event::Attempt(Attempt {
                outcome: AttemptOutcome::Error,
                error: Some(err.clone()),
                content: Vec::new(),
                usage: None,
                retry: 0,
                will_retry: false,
            }),
        );
        self.end_step(id, StepOutcome::Failed, None);
        self.after_failed_step(purpose, err);
    }

    fn after_failed_step(&mut self, purpose: Purpose, err: ErrorInfo) {
        if purpose == Purpose::Title {
            return self.finish_title(None);
        }
        // A summary only saves room: without one the thread is trimmed, as
        // when summaries are off, and the reply step runs. The turn is
        // marked summarized, so the next plan asks for no summary again.
        if purpose == Purpose::Summary && self.turn.is_some() {
            return self.reply_step();
        }
        let reason = err.message.clone();
        self.end_turn(TurnStop::Failed, Some(reason), Some(err), None);
    }

    pub(crate) fn end_step(&mut self, id: StepId, outcome: StepOutcome, usage: Option<Usage>) {
        let started = match self.turn.as_ref().map(|t| &t.phase) {
            Some(Phase::Model(s)) => s.started,
            Some(Phase::Tools(c)) => c.started,
            _ => self.now,
        };
        self.emit(
            Some(id),
            Event::StepEnd(StepEnd {
                outcome,
                duration_ms: self.now.saturating_sub(started),
                usage,
            }),
        );
        if let Some(t) = self.turn.as_mut() {
            t.phase = Phase::Between;
        }
        self.write_notices();
    }

    /// A streamed event for `of`'s request. One for any step but the one
    /// whose reply is streaming is dropped: its stream outlived the step.
    /// So is one for a step waiting to retry: nothing of it is in flight.
    pub(crate) fn model_event(&mut self, of: &StepId, ev: ModelEvent) {
        let now = self.now;
        let (session, after) = (self.id.clone(), self.seq);
        let Some(t) = self.turn.as_mut() else { return };
        let turn = t.id.clone();
        let Phase::Model(step) = &mut t.phase else {
            return;
        };
        if &step.id != of || t.waiting.is_some() {
            return;
        }
        match ev {
            ModelEvent::Text(text) | ModelEvent::Reasoning(text) if text.is_empty() => {}
            ModelEvent::Text(text) => {
                let i = append(&mut step.blocks, &text, false);
                step.stream.push(chunk(i, &text, now, step.started));
                let mut text = text;
                if step.purpose == Purpose::Reply {
                    if let Some(keep) = step.text_watch.push(&text) {
                        return self.repeated_text(keep);
                    }
                    // A call written as text is not shown while it streams.
                    let Some(shown) = crate::calls::text::live(step, i) else {
                        return;
                    };
                    text = shown;
                }
                let d = LiveDelta {
                    session,
                    turn,
                    step: step.id.clone(),
                    after_seq: after,
                    block: i as u32,
                    kind: DeltaKind::Text,
                    text,
                    call: None,
                    tool: None,
                };
                self.out.push(Output::Delta(d));
                self.save_partial();
            }
            ModelEvent::Reasoning(text) => {
                let i = append(&mut step.blocks, &text, true);
                step.stream.push(chunk(i, &text, now, step.started));
                if step.purpose == Purpose::Reply {
                    step.live.reasoning(&text);
                }
                let d = LiveDelta {
                    session,
                    turn,
                    step: step.id.clone(),
                    after_seq: after,
                    block: i as u32,
                    kind: DeltaKind::Reasoning,
                    text,
                    call: None,
                    tool: None,
                };
                self.out.push(Output::Delta(d));
                self.save_partial();
            }
            ModelEvent::ToolCall { tool, input } => step.calls.push((tool, input)),
            ModelEvent::ToolInput { index, tool, text } => {
                self.tool_fragment(index, tool, text);
            }
            ModelEvent::Refusal(text) => step.refusal = Some(text),
            ModelEvent::Usage(usage) => step.reported = Some(usage),
            ModelEvent::Done { stop, usage } => {
                step.reported = None;
                step.usage = step.usage.plus(usage);
                self.finish_model_step(stop, usage);
            }
        }
    }
}

/// A step with no output, keeping its identity and timing.
pub(crate) fn step_shell(step: &Step) -> Step {
    Step {
        id: step.id.clone(),
        purpose: step.purpose.clone(),
        started: step.started,
        blocks: Vec::new(),
        stream: Vec::new(),
        calls: Vec::new(),
        refusal: None,
        retry: step.retry,
        usage: step.usage,
        summary: None,
        early: Vec::new(),
        empties: step.empties,
        reported: None,
        estimate: step.estimate,
        text_watch: Default::default(),
        saved: (step.saved.0, (0, 0)),
        texted: Vec::new(),
        live: Default::default(),
    }
}

/// Append streamed text to the last block of its kind, or a new one.
fn append(blocks: &mut Vec<Block>, text: &str, reasoning: bool) -> usize {
    let block = match reasoning {
        false => Block::text(text),
        true => Block::Reasoning {
            text: text.to_owned(),
            elapsed_ms: None,
        },
    };
    extend_reply(blocks, std::slice::from_ref(&block));
    blocks.len() - 1
}

fn chunk(block: usize, text: &str, now: Millis, started: Millis) -> Chunk {
    Chunk(
        block as u32,
        text.len() as u32,
        now.saturating_sub(started) as u32,
    )
}

pub(crate) fn text_of(blocks: &[Block]) -> String {
    blocks
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}
