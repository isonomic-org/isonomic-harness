// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tool calls inside a step: guards, policy and approvals, the pre_tool and
//! post_tool links, questions, batches, client tools whose app is gone, and
//! sealing on cancel. Every call gets exactly one recorded result. A
//! running call's output is taken in `tools/output.rs`.

use crate::calls::{Notes, Prepared};
use crate::decide::DenialKey;
use crate::machine::{Phase, Session, Step};
use crate::repeat::{self, Repeat};
use crate::*;
use harness_core::access::Access;
use harness_core::kits::runtime::tool_errors;
use harness_core::skills;
use harness_tools::{limit_output, plan_batches, QuestionSpec, ToolDone};
use std::collections::BTreeMap;

mod cancel;
mod drive;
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
    /// Answered when it was made ready: given when dispatched.
    pub(crate) answer: Option<ToolDone>,
    /// What making it ready learned, for the result's meta.
    pub(crate) notes: Notes,
    /// It got past the checks of its input: the step is no strike.
    pub(crate) valid: bool,
    /// The interceptors were asked: their warning, if they asked.
    pub(crate) screened: Option<Option<String>>,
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
        (step, started, usage): (StepId, Millis, Usage),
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
                answer: None,
                notes: Notes::default(),
                valid: true,
                screened: None,
            };
            (call.record.call.clone(), call)
        });
        Calls {
            step,
            started,
            usage,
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

/// The host's answer to an open `question` that closes without the
/// person: skipped, with `reason` when it has one.
pub(crate) fn host_skipped(question: QuestionId, reason: Option<AnswerReason>) -> Answer {
    Answer {
        question,
        selected: Vec::new(),
        text: None,
        skipped: true,
        reason,
        by: host(),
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
        let prepared = self.prepared(&step, false);
        let planned: Vec<(CallId, Concurrency)> = prepared
            .iter()
            .map(|(p, c)| (p.logged().call.clone(), c.clone()))
            .collect();
        let batches = plan_batches(&planned);
        let batch_of = |id: &CallId| {
            let n = batches.iter().position(|b| b.contains(id));
            n.filter(|n| batches[*n].len() > 1).map(|n| n as u32)
        };
        let mut calls = BTreeMap::new();
        let most = self.step_calls();
        for (n, (p, _)) in prepared.into_iter().enumerate() {
            let (mut logged, run, spec, answer, notes, valid) = match p {
                Prepared::Run {
                    logged,
                    run,
                    spec,
                    notes,
                } => (logged, run, Some(spec), None, notes, true),
                Prepared::Answered {
                    logged,
                    done,
                    valid,
                    notes,
                } => (logged.clone(), logged, None, Some(done), notes, valid),
            };
            logged.batch = batch_of(&logged.call);
            self.emit(Some(step.id.clone()), Event::ToolCall(logged.clone()));
            let record = ToolCall {
                batch: logged.batch,
                ..run
            };
            calls.insert(
                logged.call.clone(),
                Call {
                    record,
                    spec,
                    state: State::Waiting,
                    began: self.now,
                    access: None,
                    over: n >= most,
                    typed: false,
                    allowed: None,
                    answer,
                    notes,
                    valid,
                    screened: None,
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

    /// The step's calls made ready, in the order the model made them, each
    /// with the concurrency of the tool that runs.
    pub(crate) fn prepared(
        &mut self,
        step: &Step,
        reply_cut: bool,
    ) -> Vec<(Prepared, Concurrency)> {
        let mut out = Vec::new();
        let written = step.calls.len() - step.texted.len();
        for (n, (tool, raw)) in step.calls.iter().enumerate() {
            let id = self.call_id(&step.early, n, tool);
            let p = match n.checked_sub(written).map(|k| &step.texted[k]) {
                Some(unread) => self.prepare_written(id, tool, raw, unread.as_deref(), reply_cut),
                None => self.prepare(id, tool, raw, reply_cut),
            };
            let conc = match &p {
                Prepared::Run { spec, .. } => spec.concurrency.clone(),
                Prepared::Answered { logged, .. } => {
                    let spec = self
                        .offered_tools()
                        .into_iter()
                        .find(|t| t.name == logged.tool);
                    spec.map_or(Concurrency::Serial, |s| s.concurrency)
                }
            };
            out.push((p, conc));
        }
        out
    }

    /// Policy allowed the call: the pre_tool links, then run it.
    pub(crate) fn run(&mut self, id: CallId) {
        let now = self.now;
        let Some(call) = self.calls_mut().and_then(|c| c.calls.get_mut(&id)) else {
            return;
        };
        call.began = now;
        let approved = matches!(call.state, State::Approval(..)) || call.allowed.is_some();
        let (rec, spec) = (call.record.clone(), call.spec.clone());
        let screened = call.screened.is_some();
        let mut ask = false;
        // A call screened before it was asked is not screened again.
        if !screened {
            match self.screen(&id, &rec) {
                Link::Deny(reason) => {
                    let code = harness_core::policy_codes::INTERCEPTOR_DENIED;
                    return self.finish(&id, ToolDone::denied_as(code, &reason), false);
                }
                Link::Ask(_) => ask = true,
                Link::Pass => {}
            }
        }
        let Some(spec) = spec else { return };
        if ask && !approved {
            let rule = harness_core::ApprovalRule::Autonomy;
            return self.judged(id, &rec, &spec, harness_policy::Verdict::Ask(rule));
        }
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

    /// Ask the interceptors about a call, once: their merged answer, and
    /// the warning of an ask kept on the call.
    pub(crate) fn screen(&mut self, id: &CallId, rec: &ToolCall) -> Link {
        let answer = crate::interceptors::ask_all(&mut self.links, |l| l.pre_tool(rec));
        let warning = match &answer {
            Link::Ask(r) => Some(r.clone()),
            _ => None,
        };
        if let Some(call) = self.calls_mut().and_then(|c| c.calls.get_mut(id)) {
            call.screened = Some(warning);
        }
        answer
    }

    /// Count a finished call on the turn's breaker; the third denial in a
    /// row tells the model to stop.
    fn note_breaker(&mut self, asked: Option<&ApprovalId>, ran: bool, done: &mut ToolDone) {
        let basis = asked.and_then(|a| {
            self.events.iter().rev().find_map(|e| match &e.event {
                Event::ApprovalDecision(d) if &d.approval == a => Some(d.basis.clone()),
                _ => None,
            })
        });
        let Some(t) = self.turn.as_mut() else { return };
        if let Some(stop) = t.breaker.note(&done.outcome, basis.as_ref(), ran) {
            for b in &mut done.content {
                if let Block::Text { text } = b {
                    text.push_str("\n\n");
                    text.push_str(stop);
                    return;
                }
            }
            done.content.push(Block::text(stop));
        }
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
        let asked = match &call.state {
            State::Approval(a, _) => Some(a.clone()),
            _ => None,
        };
        call.state = State::Done;
        let (rec, began, notes) = (call.record.clone(), call.began, call.notes.clone());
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
        crate::guard::withhold(&rec.tool, &rec.effects, &mut done);
        if crate::guard::scan(&rec.effects, &mut done) {
            crate::guard::found(&mut self.findings, &rec.tool);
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
        // Counted after the repeat check, which reads the result as the
        // tool gave it.
        self.note_breaker(asked.as_ref(), ran, &mut done);
        let refused = done
            .error
            .as_ref()
            .is_some_and(|e| e.code == tool_errors::REPEAT);
        let memory = (done.outcome == ToolOutcome::Ok).then(|| std::mem::take(&mut done.memory));
        for mut a in done.artifacts.clone() {
            a.call = Some(id.clone());
            self.emit(Some(step.clone()), Event::Artifact(a));
        }
        // A call that reached its tool and failed still brought back what
        // the tool read: an error's text can carry untrusted content.
        // A memory or session search that found nothing read nothing.
        let searched = matches!(rec.tool.as_str(), "memory_search" | "session_search");
        if notes_flags(&done.outcome, ran) && !(searched && done.outcome != ToolOutcome::Ok) {
            self.flags.note(&effects);
            self.flags.untrusted |= skills::personal_text(&rec.tool, done.meta.as_ref())
                || harness_core::memory::untrusted_result(&rec.tool, done.meta.as_ref());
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
                meta: notes.merge(done.meta),
            }),
        );
        self.emit_memory(&step, memory.unwrap_or_default());
        if repeat == Repeat::Stop || refused {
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
