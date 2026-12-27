// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tool calls inside a step: guards, policy and approvals, the pre_tool and
//! post_tool links, questions, batches, client tools whose app is gone, and
//! sealing on cancel. Every call gets exactly one recorded result. A
//! running call's output is taken in `tools/output.rs`.

use crate::decide::DenialKey;
use crate::machine::{Phase, Session, Step};
use crate::repeat::{self, Repeat};
use crate::*;
use harness_core::access::Access;
use harness_core::skills;
use harness_tools::{guard, limit_output, plan_batches, QuestionSpec, ToolDone};
use std::collections::BTreeMap;

mod cancel;
mod output;

pub(crate) struct Calls {
    pub(crate) step: StepId,
    pub(crate) started: Millis,
    pub(crate) usage: Usage,
    batches: Vec<Vec<CallId>>,
    next: usize,
    /// A batch is being dispatched: its results do not start the next.
    pub(crate) driving: bool,
    pub(crate) calls: BTreeMap<CallId, Call>,
    /// Tools whose call in this step was denied, with the reason: their
    /// other calls of the step that would ask end denied the same way.
    pub(crate) denied: BTreeMap<DenialKey, String>,
}

pub(crate) struct Call {
    pub(crate) record: ToolCall,
    pub(crate) spec: Option<ToolSpec>,
    pub(crate) state: State,
    began: Millis,
    /// What resolving said, for a kit call.
    pub(crate) access: Option<Access>,
    /// Past the step's limit (the preset's `max_calls_per_step`, at most
    /// [`MAX_STEP_CALLS`]): refused, never run.
    pub(crate) over: bool,
    /// Resolved as a call that cannot be undone and that no grant allows
    /// without asking: its approval asks for a typed confirmation.
    pub(crate) typed: bool,
    /// Covered by a batch approval that was allowed, under this rule: it
    /// runs when dispatched if policy still asks under it (`gates`).
    pub(crate) allowed: Option<ApprovalRule>,
}

impl Calls {
    /// The step's calls, in the order the model made them.
    pub(crate) fn order(&self) -> Vec<CallId> {
        self.batches.iter().flatten().cloned().collect()
    }

    /// A step a restart left waiting on one question: its calls as
    /// recorded, in one batch already dispatched, every one done but the
    /// asked one, which waits for its answer.
    pub(crate) fn waiting_on(
        (step, started): (StepId, Millis),
        records: Vec<ToolCall>,
        (asked, question, spec): (CallId, QuestionId, QuestionSpec),
        now: Millis,
    ) -> Self {
        let batch: Vec<CallId> = records.iter().map(|r| r.call.clone()).collect();
        let calls = records.into_iter().map(|record| {
            let state = match record.call == asked {
                true => State::Question(question.clone(), spec.clone()),
                false => State::Done,
            };
            let call = Call {
                record,
                spec: None,
                state,
                began: now,
                access: None,
                over: false,
                typed: false,
                allowed: None,
            };
            (call.record.call.clone(), call)
        });
        Calls {
            step,
            started,
            usage: Usage::default(),
            batches: vec![batch],
            next: 1,
            driving: false,
            calls: calls.collect(),
            denied: BTreeMap::new(),
        }
    }

    /// The questions the step's calls wait on.
    pub(crate) fn questions(&self) -> Vec<QuestionId> {
        let asked = self.calls.values().filter_map(|c| match &c.state {
            State::Question(q, _) => Some(q.clone()),
            _ => None,
        });
        asked.collect()
    }

    /// The calls of the batch being dispatched.
    pub(crate) fn current(&self) -> Vec<CallId> {
        let at = self.next.checked_sub(1);
        at.and_then(|n| self.batches.get(n))
            .cloned()
            .unwrap_or_default()
    }
}

/// The most tool calls of one step that may ever run, whatever the preset
/// says. The model is told to make the rest again in its next step.
pub const MAX_STEP_CALLS: usize = 64;

#[derive(Clone, PartialEq)]
pub(crate) enum State {
    Waiting,
    Resolving,
    Approval(ApprovalId, Option<Millis>),
    Question(QuestionId, QuestionSpec),
    Running,
    Done,
}

pub(crate) fn host() -> Decider {
    Decider {
        scope: DeciderScope::Host,
        app: None,
    }
}

impl Session {
    /// The most tool calls of one step that run.
    fn step_calls(&self) -> usize {
        let most = self.cfg.preset.policy.max_calls_per_step as usize;
        most.clamp(1, MAX_STEP_CALLS)
    }

    pub(crate) fn calls_mut(&mut self) -> Option<&mut Calls> {
        match self.turn.as_mut().map(|t| &mut t.phase) {
            Some(Phase::Tools(c)) => Some(c),
            _ => None,
        }
    }

    /// The model called tools: record the calls, then run the first batch.
    pub(crate) fn begin_calls(&mut self, step: Step) {
        let (planned, mut list) = self.call_records(&step);
        let offered = self.offered_tools();
        let batches = plan_batches(&planned);
        let mut calls = BTreeMap::new();
        for (n, batch) in batches.iter().enumerate() {
            for id in batch {
                let Some(rec) = list.iter_mut().find(|c| &c.call == id) else {
                    continue;
                };
                if batch.len() > 1 {
                    rec.batch = Some(n as u32);
                }
            }
        }
        let most = self.step_calls();
        for (n, rec) in list.into_iter().enumerate() {
            self.emit(Some(step.id.clone()), Event::ToolCall(rec.clone()));
            let spec = offered.iter().find(|t| t.name == rec.tool).cloned();
            calls.insert(
                rec.call.clone(),
                Call {
                    record: rec,
                    spec,
                    state: State::Waiting,
                    began: self.now,
                    access: None,
                    over: n >= most,
                    typed: false,
                    allowed: None,
                },
            );
        }
        if let Some(t) = self.turn.as_mut() {
            t.repeats.next_step();
            t.phase = Phase::Tools(Calls {
                step: step.id.clone(),
                started: step.started,
                usage: step.usage,
                batches,
                next: 0,
                driving: false,
                calls,
                denied: BTreeMap::new(),
            });
        }
        self.drive();
    }

    /// The step's calls as recorded, with their ids and the concurrency
    /// of their tools, in the order the model made them.
    pub(crate) fn call_records(
        &mut self,
        step: &Step,
    ) -> (Vec<(CallId, Concurrency)>, Vec<ToolCall>) {
        let mut planned = Vec::new();
        let mut list = Vec::new();
        let offered = self.offered_tools();
        for (n, (tool, raw)) in step.calls.iter().enumerate() {
            let id = self.call_id(&step.early, n, tool);
            let spec = offered.iter().find(|t| &t.name == tool).cloned();
            let (input, input_raw) = match serde_json::from_str::<Value>(raw) {
                Ok(v) => (v, None),
                Err(_) => (Value::Null, Some(raw.clone())),
            };
            let conc = spec
                .as_ref()
                .map_or(Concurrency::Serial, |s| s.concurrency.clone());
            planned.push((id.clone(), conc));
            list.push(ToolCall {
                call: id,
                tool: tool.clone(),
                kind: spec.as_ref().map_or(ToolKind::Engine, |s| s.kind.clone()),
                input,
                input_raw,
                effects: spec.as_ref().map(|s| s.effects.clone()).unwrap_or_default(),
                batch: None,
                child: None,
            });
        }
        (planned, list)
    }

    /// Dispatch batches, one after another, for as long as the one before
    /// has every result; then end the step and start the next. A loop: a
    /// call that ends as it is dispatched (refused, denied, shown) reports
    /// back here without starting the next batch from inside this one.
    pub(crate) fn drive(&mut self) {
        loop {
            let Some(c) = self.calls_mut() else { return };
            let last = c.next.checked_sub(1).and_then(|n| c.batches.get(n));
            let open = last.is_some_and(|b| {
                b.iter()
                    .any(|id| c.calls.get(id).is_some_and(|x| x.state != State::Done))
            });
            if c.driving || open {
                return;
            }
            if c.next >= c.batches.len() {
                let (step, usage) = (c.step.clone(), c.usage);
                self.end_step(step, StepOutcome::ToolCalls, Some(usage));
                return self.reply_step();
            }
            let batch = c.batches[c.next].clone();
            c.next += 1;
            c.driving = true;
            for id in batch {
                self.dispatch(id);
            }
            if let Some(c) = self.calls_mut() {
                c.driving = false;
            }
        }
    }

    fn dispatch(&mut self, id: CallId) {
        let policy = self.cfg.preset.policy.clone();
        let flags = self.flags;
        let Some(c) = self.calls_mut() else { return };
        let Some(call) = c.calls.get(&id) else { return };
        // A call a batch approval covers is already asked, or decided.
        if call.state != State::Waiting {
            return;
        }
        let (rec, allowed) = (call.record.clone(), call.allowed.clone());
        if call.over {
            let most = self.step_calls();
            let msg = format!(
                "Only the first {most} tool calls of a step run. Make this call again, \
                 or fewer calls at a time."
            );
            return self.finish(
                &id,
                ToolDone::error(runtime::errors::TOOL_TOO_MANY, &msg),
                false,
            );
        }
        let Some(spec) = call.spec.clone() else {
            let msg = format!("There is no tool named {}.", rec.tool);
            return self.finish(&id, ToolDone::error("tool.unknown", &msg), false);
        };
        if spec.kind == ToolKind::Display {
            return self.display_call(&id, &rec);
        }
        if spec.name == crate::widgets::FIND_WIDGET && spec.kind == ToolKind::Engine {
            return self.find_widget_call(&id, &rec);
        }
        if crate::ask::is_ask(&spec) {
            if let Some(refused) = self.ask_refusal(&rec) {
                return self.finish(&id, refused, false);
            }
        }
        if let Err(g) = guard(&spec, &rec.input, rec.input_raw.as_deref()) {
            return self.finish(&id, ToolDone::error("tool.input", &g.message), false);
        }
        if spec.scope.is_some() {
            return self.resolve(id, rec, spec);
        }
        if let Some(rule) = allowed {
            return self.go_ahead(id, &rec, &spec, rule);
        }
        let verdict = match self.memory_verdict(&spec, &rec) {
            Some(Err(refused)) => return self.finish(&id, refused, false),
            Some(Ok(verdict)) => verdict,
            None => policy.policy.evaluate(&spec, &flags),
        };
        self.judged(id, &rec, &spec, verdict);
    }

    /// Policy allowed the call: the pre_tool links, then run it.
    pub(crate) fn run(&mut self, id: CallId) {
        let now = self.now;
        let Some(call) = self.calls_mut().and_then(|c| c.calls.get_mut(&id)) else {
            return;
        };
        call.began = now;
        let (rec, spec) = (call.record.clone(), call.spec.clone());
        for l in &mut self.links {
            if let Link::Deny(reason) = l.pre_tool(&rec) {
                return self.finish(&id, ToolDone::denied(&reason), false);
            }
        }
        let Some(spec) = spec else { return };
        if let Some(call) = self.calls_mut().and_then(|c| c.calls.get_mut(&id)) {
            call.state = State::Running;
        }
        if spec.kind == ToolKind::Client {
            // Answered within the client timeout of being sent, so the
            // model reads the timeout and goes on. An ask waits on the
            // person, who may take as long as they like.
            let answer_by = match crate::ask::is_ask(&spec) {
                true => None,
                false => Some(self.now + self.cfg.preset.policy.client_timeout_ms),
            };
            self.client
                .start(id.clone(), self.app.clone(), spec.name.clone(), answer_by);
            if self.client_gone {
                self.awaiting();
            }
        }
        self.out.push(Output::RunTool { call: rec, spec });
    }

    /// Record a call's result (once) and move on when its batch is done.
    pub(crate) fn finish(&mut self, id: &CallId, done: ToolDone, ran: bool) {
        self.finish_as(id, done, ran, None);
    }

    /// [`finish`](Self::finish), with a display call's outcome.
    pub(crate) fn finish_as(
        &mut self,
        id: &CallId,
        done: ToolDone,
        ran: bool,
        display: Option<DisplayOutcome>,
    ) {
        let max = self.cfg.max_tool_output;
        let now = self.now;
        let Some(c) = self.calls_mut() else { return };
        let step = c.step.clone();
        let Some(call) = c.calls.get_mut(id) else {
            return;
        };
        if call.state == State::Done {
            return;
        }
        call.state = State::Done;
        let (rec, began) = (call.record.clone(), call.began);
        let effects = Access::narrow(call.access.as_ref(), &rec.effects);
        let mut done = done;
        if ran {
            for l in &mut self.links {
                if let PostTool::Replace(d) = l.post_tool(&rec, &done) {
                    done = d;
                    break;
                }
            }
        }
        let mut done = limit_output(done, max);
        let repeat = match self.turn.as_mut() {
            Some(t) => {
                let digest = repeat::result_digest(&done.content);
                t.repeats.push(repeat::call_signature(&rec), digest)
            }
            None => Repeat::None,
        };
        if repeat == Repeat::Note {
            done.content = repeat::with_note(done.content);
        }
        let memory = (done.outcome == ToolOutcome::Ok).then(|| std::mem::take(&mut done.memory));
        for mut a in done.artifacts.clone() {
            a.call = Some(id.clone());
            self.emit(Some(step.clone()), Event::Artifact(a));
        }
        // A call that reached its tool and failed still brought back what
        // the tool read: an error's text can carry untrusted content.
        if notes_flags(&done.outcome, ran) {
            self.flags.note(&effects);
            self.flags.untrusted |= skills::personal_text(&rec.tool, done.meta.as_ref());
        }
        self.emit(
            Some(step.clone()),
            Event::ToolResult(ToolResult {
                call: id.clone(),
                outcome: done.outcome,
                content: done.content,
                error: done.error,
                truncated: done.truncated,
                duration_ms: ran.then(|| now.saturating_sub(began)),
                display,
                meta: done.meta,
            }),
        );
        self.emit_memory(&step, memory.unwrap_or_default());
        if repeat == Repeat::Stop {
            let code = runtime::errors::LOOP_REPEATED_CALLS;
            let err = ErrorInfo::new(code, runtime::REPEATED_CALLS);
            return self.stop_with(TurnStop::Failed, None, Some(err));
        }
        self.drive();
    }
}

/// Whether a result sets the session's data flags with its call's effects:
/// a result that is ok, or an error from a call that ran. A call that was
/// denied, refused before it ran or cancelled brought nothing in. Such a
/// result of a skill tool also sets the untrusted flag when it carries a
/// personal skill's text (`skills::personal_text`).
pub(crate) fn notes_flags(outcome: &ToolOutcome, ran: bool) -> bool {
    *outcome == ToolOutcome::Ok || (ran && *outcome == ToolOutcome::Error)
}
