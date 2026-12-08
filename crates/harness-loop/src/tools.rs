// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tool calls inside a step: guards, policy and approvals, the pre_tool and
//! post_tool links, questions, batches, client tools whose app is gone, and
//! sealing on cancel. Every call gets exactly one recorded result.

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
    driving: bool,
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
    over: bool,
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

/// What a denial is remembered by in a step: the tool, and the scope the
/// call resolved to when it has one.
pub(crate) type DenialKey = (String, Option<String>);

pub(crate) fn denial_key(call: &Call) -> DenialKey {
    let scope = call.access.as_ref().map(|a| a.scope.id.clone());
    (call.record.tool.clone(), scope)
}

/// The result of a call that was not asked because an earlier one was
/// turned down.
pub(crate) fn skipped(tool: &str, reason: &str) -> String {
    format!("An earlier call to {tool} in this step was not approved ({reason}), so this one was not asked.")
}

fn host() -> Decider {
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
        for (tool, raw) in &step.calls {
            let id = CallId::new(self.next_id("cal"));
            let spec = self.cfg.tools.iter().find(|t| &t.name == tool).cloned();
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
            let spec = self.cfg.tools.iter().find(|t| t.name == rec.tool).cloned();
            calls.insert(
                rec.call.clone(),
                Call {
                    record: rec,
                    spec,
                    state: State::Waiting,
                    began: self.now,
                    access: None,
                    over: n >= most,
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
    fn drive(&mut self) {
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
        let rec = call.record.clone();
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
        let verdict = policy.policy.evaluate(&spec, &flags);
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
        let done = limit_output(done, max);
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
            Some(step),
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

    fn decide(&mut self, id: CallId, d: ApprovalDecision) {
        let step = self.calls_mut().map(|c| c.step.clone());
        let (decision, basis) = (d.decision.clone(), d.basis.clone());
        self.emit(step, Event::ApprovalDecision(d));
        if decision == Decision::Allow {
            return self.run(id);
        }
        let reason = match basis {
            Basis::Ambiguous => "The answer was unclear, so this was not done.",
            Basis::Timeout => "No one approved this in time, so it was not done.",
            Basis::Cancelled => "The turn was stopped before this was approved.",
            _ => "The person denied this action.",
        };
        if basis == Basis::Cancelled {
            return self.finish(&id, ToolDone::denied(reason), false);
        }
        // One denial ends the asking for that tool, on that scope, in this
        // step: later calls are not asked, and open approvals for it close.
        let key = self
            .calls_mut()
            .and_then(|c| c.calls.get(&id))
            .map(denial_key);
        let Some(key) = key else {
            return self.finish(&id, ToolDone::denied(reason), false);
        };
        let open: Vec<(CallId, ApprovalId)> = self
            .calls_mut()
            .map(|c| {
                c.denied
                    .entry(key.clone())
                    .or_insert_with(|| reason.to_owned());
                c.driving = true;
                let same = c
                    .calls
                    .iter()
                    .filter(|(other, x)| **other != id && denial_key(x) == key);
                same.filter_map(|(other, x)| match &x.state {
                    State::Approval(a, _) => Some((other.clone(), a.clone())),
                    _ => None,
                })
                .collect()
            })
            .unwrap_or_default();
        self.finish(&id, ToolDone::denied(reason), false);
        for (other, approval) in open {
            let d = ApprovalDecision {
                remember: None,
                approval,
                decision: Decision::Deny,
                basis: Basis::Policy,
                by: host(),
                answer: None,
                reason: None,
            };
            let step = self.calls_mut().map(|c| c.step.clone());
            self.emit(step, Event::ApprovalDecision(d));
            let said = skipped(&key.0, reason);
            self.finish(&other, ToolDone::denied(&said), false);
        }
        if let Some(c) = self.calls_mut() {
            c.driving = false;
        }
        self.drive();
    }

    pub(crate) fn tick(&mut self) {
        let now = self.now;
        let expired: Vec<(CallId, ApprovalId)> = self
            .calls_mut()
            .map(|c| {
                c.calls
                    .iter()
                    .filter_map(|(id, x)| match &x.state {
                        State::Approval(a, Some(t)) if *t <= now => Some((id.clone(), a.clone())),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (id, approval) in expired {
            let d = ApprovalDecision {
                remember: None,
                approval,
                decision: Decision::Deny,
                basis: Basis::Timeout,
                by: host(),
                answer: None,
                reason: None,
            };
            self.decide(id, d);
        }
        for (id, done) in self.client.expired(now) {
            self.out.push(Output::CancelTool(id.clone()));
            self.finish(&id, done, false);
        }
    }

    fn awaiting(&mut self) {
        let timeout = self.cfg.preset.policy.client_timeout_ms;
        let calls = self.client.gone(&self.app.clone(), self.now, timeout);
        let mut open = self.client.open();
        open.sort();
        if calls.is_empty() && open.is_empty() {
            return;
        }
        let deadline = self.client.next_deadline();
        self.emit(
            None,
            Event::SessionStatus(SessionStatus {
                status: Status::AwaitingClient,
                reason: Some("The app that runs these tools is not connected.".into()),
                calls: open,
                deadline,
            }),
        );
    }

    pub(crate) fn client_gone(&mut self) {
        if self.client_gone {
            return;
        }
        self.client_gone = true;
        self.awaiting();
    }

    pub(crate) fn client_back(&mut self) {
        if !self.client_gone {
            return;
        }
        self.client_gone = false;
        self.client.back(&self.app.clone());
        self.emit(
            None,
            Event::SessionStatus(SessionStatus {
                status: Status::Active,
                reason: None,
                calls: Vec::new(),
                deadline: None,
            }),
        );
    }

    /// Seal every outstanding call on cancel or a budget stop.
    pub(crate) fn cancel_calls(&mut self, mut calls: Calls, outcome: StepOutcome) {
        let step = calls.step.clone();
        let ids: Vec<CallId> = calls.calls.keys().cloned().collect();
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
                State::Approval(approval, _) => {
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
