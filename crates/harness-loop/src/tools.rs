// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tool calls inside a step: guards, policy and approvals, the pre_tool and
//! post_tool links, questions, batches, client tools whose app is gone, and
//! sealing on cancel. Every call gets exactly one recorded result.

use crate::decide::DenialKey;
use crate::machine::{Phase, Session, Step};
use crate::*;
use harness_core::access::Access;
use harness_core::skills;
use harness_tools::{guard, limit_output, plan_batches, QuestionSpec, ToolDone};
use std::collections::BTreeMap;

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
            return self.finish(&id, ToolDone::error("tool.too_many", &msg), false);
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
        self.drive();
    }

    pub(crate) fn tool_output(&mut self, id: CallId, output: ToolOutput) {
        let running = self
            .calls_mut()
            .and_then(|c| c.calls.get(&id))
            .is_some_and(|c| c.state == State::Running);
        if !running {
            self.out.push(Output::Refused(Refusal::NotOpen));
            return;
        }
        let late = self
            .calls_mut()
            .and_then(|c| c.calls.get(&id))
            .is_some_and(|c| c.record.kind == ToolKind::Client)
            && !self.client.finish(&id);
        if late {
            self.out.push(Output::Refused(Refusal::NotOpen));
            return;
        }
        // Answered while shown awaiting the app: say so before going on.
        self.settle_awaiting();
        match output {
            ToolOutput::Done(done) => self.finish(&id, done, true),
            ToolOutput::Ask(q) => {
                let question = QuestionId::new(self.next_id("qst"));
                let step = self.calls_mut().map(|c| c.step.clone());
                self.emit(
                    step,
                    Event::Question(Question {
                        question: question.clone(),
                        call: Some(id.clone()),
                        prompt: q.prompt.clone(),
                        options: q.options.clone(),
                        multiple: q.multiple,
                        free_text: q.free_text,
                    }),
                );
                if let Some(c) = self.calls_mut().and_then(|c| c.calls.get_mut(&id)) {
                    c.state = State::Question(question, q);
                }
            }
        }
    }

    pub(crate) fn answer(&mut self, a: Answer) {
        let found = self.calls_mut().and_then(|c| {
            c.calls.iter().find_map(|(id, x)| match &x.state {
                State::Question(q, spec) if q == &a.question => Some((id.clone(), spec.clone())),
                _ => None,
            })
        });
        let Some((id, spec)) = found else {
            self.out.push(Output::Refused(Refusal::NotOpen));
            return;
        };
        let step = self.calls_mut().map(|c| c.step.clone());
        self.emit(step, Event::Answer(a.clone()));
        let text = if a.skipped {
            "The person skipped this question.".to_string()
        } else {
            let mut parts: Vec<String> = a
                .selected
                .iter()
                .map(|s| {
                    spec.options
                        .iter()
                        .find(|o| &o.id == s)
                        .map_or(s.clone(), |o| o.label.clone())
                })
                .collect();
            parts.extend(a.text.clone().filter(|t| !t.trim().is_empty()));
            parts.join(", ")
        };
        self.finish(&id, ToolDone::ok(text), true);
    }

    pub(crate) fn decision(&mut self, d: ApprovalDecision) {
        let found = self.calls_mut().and_then(|c| {
            c.calls.iter().find_map(|(id, x)| match &x.state {
                State::Approval(a, _) if a == &d.approval => Some(id.clone()),
                _ => None,
            })
        });
        let Some(id) = found else {
            self.out.push(Output::Refused(Refusal::NotOpen));
            return;
        };
        self.decide(id, d);
    }

    /// Seal every outstanding call on cancel or a budget stop.
    pub(crate) fn cancel_calls(&mut self, mut calls: Calls, outcome: StepOutcome) {
        let step = calls.step.clone();
        let ids: Vec<CallId> = calls.calls.keys().cloned().collect();
        // A batch approval is decided once, whatever number of calls it
        // covers.
        let mut closed: Vec<ApprovalId> = Vec::new();
        for id in ids {
            let Some(c) = calls.calls.get_mut(&id) else {
                continue;
            };
            match std::mem::replace(&mut c.state, State::Done) {
                State::Done => continue,
                State::Running => {
                    self.client.finish(&id);
                    self.out.push(Output::CancelTool(id.clone()));
                }
                State::Approval(approval, _) if closed.contains(&approval) => {}
                State::Approval(approval, _) => {
                    closed.push(approval.clone());
                    let d = ApprovalDecision {
                        remember: None,
                        approval,
                        decision: Decision::Deny,
                        basis: Basis::Cancelled,
                        by: host(),
                        answer: None,
                        reason: None,
                    };
                    self.emit(Some(step.clone()), Event::ApprovalDecision(d));
                }
                State::Question(question, _) => {
                    let a = Answer {
                        question,
                        selected: Vec::new(),
                        text: None,
                        skipped: true,
                        by: host(),
                    };
                    self.emit(Some(step.clone()), Event::Answer(a));
                }
                State::Waiting | State::Resolving => {}
            }
            let done = ToolDone::cancelled();
            self.emit(
                Some(step.clone()),
                Event::ToolResult(ToolResult {
                    call: id,
                    outcome: done.outcome,
                    content: done.content,
                    error: None,
                    truncated: None,
                    duration_ms: None,
                    display: None,
                    meta: None,
                }),
            );
        }
        // No call of a sealed step is open for the app any more.
        self.settle_awaiting();
        let usage = calls.usage;
        if let Some(t) = self.turn.as_mut() {
            t.phase = Phase::Tools(calls);
        }
        self.end_step(step, outcome, Some(usage));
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
