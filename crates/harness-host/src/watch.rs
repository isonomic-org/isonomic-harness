// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keeping host state in step with the log (approvals, questions, audit,
//! budgets), and the watchdog: faults, hangs and deadlines.

use crate::exec::lock;
use crate::host::{Inner, Slot};
use crate::purge::Read;
use crate::traits::*;
use crate::types::*;
use harness_core::*;
use harness_loop::Input as LoopInput;
use harness_policy::{Meter, PendingApproval};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;

/// What a session's own log says it used: the usage of every `step.end`.
pub(crate) fn used(id: &SessionId, events: &[SessionEvent]) -> Usage {
    let own = events.iter().filter(|e| &e.session == id);
    own.fold(Usage::default(), |sum, e| match &e.event {
        Event::StepEnd(StepEnd { usage: Some(u), .. }) => sum.plus(*u),
        _ => sum,
    })
}

impl Inner {
    /// Hold a session loaded from the store, with what it `used` before
    /// on its meter and on its app's, so a restart hands no budget back.
    /// Its meter runs from `since`, when the session was created. It is
    /// not held when a purge of its app has ended since `read_at`.
    pub(crate) fn admit_loaded(
        &self,
        slot: Arc<Slot>,
        used: &Usage,
        (since, read_at): (Millis, u64),
    ) -> Result<Arc<Slot>, HostError> {
        let mut meter = Meter::start(since);
        meter.add(used);
        *lock(&slot.meter) = meter;
        let held = self.admit(&slot.id, slot.clone(), Read::Log(read_at))?;
        // Counted once for its app: only when this load is the one kept.
        if Arc::ptr_eq(&held, &slot) {
            let now = self.now();
            let mut st = lock(&self.state);
            let app = st.app_meters.entry(slot.app.clone());
            app.or_insert_with(|| Meter::start(now)).add(used);
        }
        Ok(held)
    }

    /// Questions a restart left waiting still wait: answers find them.
    pub(crate) fn still_asked(&self, id: &SessionId, asked: Vec<QuestionId>) {
        let mut st = lock(&self.state);
        st.questions
            .extend(asked.into_iter().map(|q| (id.clone(), q)));
    }

    /// Keep the registry, approvals, questions, audit and meters in step
    /// with the log. Returns a budget hit, if one ran out.
    pub(crate) fn observe(&self, slot: &Arc<Slot>, e: &SessionEvent) -> Option<BudgetHit> {
        {
            let mut m = lock(&slot.meta);
            m.updated_at = e.at;
            match &e.event {
                Event::Title(t) => m.title = Some(t.title.clone()),
                Event::SessionStatus(s) => m.status = s.status.clone(),
                _ => {}
            }
        }
        self.attention.saw(slot, e);
        self.notice(slot, e);
        let audit = |kind: &str, call: Option<CallId>, detail: String| AuditRecord {
            session: slot.id.clone(),
            app: slot.app.clone(),
            seq: e.seq,
            at: e.at,
            kind: kind.into(),
            call,
            detail,
        };
        let mut st = lock(&self.state);
        match &e.event {
            Event::ApprovalRequest(r) => {
                st.approvals.add(PendingApproval {
                    session: slot.id.clone(),
                    owner: slot.app.clone(),
                    request: r.clone(),
                    requested_at: e.at,
                });
                // Names and the rule only: a summary may hold a command,
                // a path or a memory.
                let tool = r.call.as_ref().and_then(|c| called(&st.audit, &slot.id, c));
                let tool = crate::audit::tool_named(tool, &r.summary);
                let detail = crate::audit::request_detail(&tool, &r.rule);
                st.audit
                    .push(audit("approval.request", r.call.clone(), detail));
            }
            Event::ApprovalDecision(d) => {
                let taken = st.approvals.take(&slot.id, &d.approval);
                st.decided.insert((slot.id.clone(), d.approval.clone()));
                let call = taken.and_then(|p| p.request.call);
                let detail = crate::audit::decision_detail(d);
                st.audit.push(audit("approval.decision", call, detail));
            }
            Event::Question(q) => {
                st.questions.insert((slot.id.clone(), q.question.clone()));
            }
            Event::Answer(a) => {
                st.questions.remove(&(slot.id.clone(), a.question.clone()));
            }
            Event::Memory(m) => {
                let r = &m.reference;
                let op = format!("{:?}", m.op).to_lowercase();
                let scope = format!("{:?}", m.scope).to_lowercase();
                let detail = format!("{op} {} revision {} ({scope})", r.id, r.revision);
                st.audit.push(audit("memory", None, detail));
            }
            // The size of a turn's screen part; never its text, title or app.
            Event::System(s) if s.origin == SystemOrigin::Context => {
                let screen = s.context.as_ref().and_then(|c| c.screen.as_ref());
                if let Some(note) = screen {
                    let detail = format!("{} bytes", note.bytes);
                    st.audit.push(audit("screen.context", None, detail));
                }
            }
            Event::CaptureStart(c) => {
                let mut detail = format!("{:?} from {:?}", c.kind, c.sources).to_lowercase();
                if let (Some(scope), Some(path)) = (&c.system_scope, &c.system_path) {
                    let path = format!("{path:?}").to_lowercase();
                    detail = format!("{detail} {scope} {path}");
                }
                st.audit.push(audit("capture.start", None, detail));
            }
            Event::CaptureEnd(c) => {
                let detail = format!("{:?} after {} ms", c.reason, c.duration_ms).to_lowercase();
                st.audit.push(audit("capture.end", None, detail));
            }
            // What became of a dictation's text; never the text, app or field.
            Event::CaptureDelivered(d) => {
                let method = d.method.as_ref().map(|m| format!(" by {m:?}"));
                let chars = d.chars.map(|n| format!(", {n} characters"));
                let detail = format!("{:?}", d.outcome) + &method.unwrap_or_default();
                let detail = (detail + &chars.unwrap_or_default()).to_lowercase();
                st.audit.push(audit("capture.delivered", None, detail));
            }
            Event::Rewound(r) => {
                let what = crate::audit::wire(&r.what);
                let detail = match &r.undoes {
                    Some(undone) => format!("{} undoes {undone}", r.rewind),
                    None => format!("{} {what} before {}", r.rewind, r.before),
                };
                st.audit.push(audit("session.rewind", None, detail));
            }
            Event::ToolCall(c) => {
                st.audit
                    .push(audit("tool.call", Some(c.call.clone()), c.tool.clone()))
            }
            Event::ToolResult(r) => {
                st.client_calls.remove(&(slot.id.clone(), r.call.clone()));
                st.early.remove(&(slot.id.clone(), r.call.clone()));
                let detail = format!("{:?}", r.outcome).to_lowercase();
                st.audit
                    .push(audit("tool.result", Some(r.call.clone()), detail));
                let tool = called(&st.audit, &slot.id, &r.call).unwrap_or_default();
                for (kind, detail) in crate::audit::for_result(&tool, r) {
                    st.audit.push(audit(kind, Some(r.call.clone()), detail));
                }
            }
            Event::StepEnd(s) => {
                let usage = s.usage?;
                let now = e.at;
                let app = st
                    .app_meters
                    .entry(slot.app.clone())
                    .or_insert_with(|| Meter::start(now));
                app.add(&usage);
                let app_hit = app.check(&self.cfg.app_limits, now);
                drop(st);
                let mut m = lock(&slot.meter);
                m.add(&usage);
                return m.check(&self.cfg.session_limits, now).or(app_hit);
            }
            _ => {}
        }
        None
    }

    /// Faults, hangs and deadlines.
    pub(crate) fn tick(self: &Arc<Self>) {
        let now = self.now();
        let (faults, slots) = {
            let mut st = lock(&self.state);
            let faults: Vec<(SessionId, Fault)> = st
                .handles
                .iter()
                .filter(|h| h.finished())
                .filter_map(|h| h.fault().map(|f| (h.session.clone(), f)))
                .collect();
            st.handles.retain(|h| !h.finished());
            let slots: Vec<Arc<Slot>> = st.sessions.values().cloned().collect();
            (faults, slots)
        };
        for (id, Fault::Panic(m)) in faults {
            if let Some(s) = self.slot(&id) {
                let err = ErrorInfo::new("task.panic", format!("Session work failed: {m}"));
                self.feed(&s, LoopInput::Fail(err));
            }
        }
        let waiting: std::collections::BTreeSet<SessionId> = {
            let st = lock(&self.state);
            st.approvals
                .list(None)
                .into_iter()
                .map(|p| p.session)
                .chain(st.questions.iter().map(|(s, _)| s.clone()))
                .chain(st.client_calls.iter().map(|(s, _)| s.clone()))
                .chain(st.wakes.keys().cloned())
                .collect()
        };
        // A held glance goes after 120 s even when no input uses it.
        if let Some(screen) = &self.screen {
            screen.expire(now);
            self.retry_orphans();
        }
        self.retry_unheard();
        for s in &slots {
            self.tick_captures(s);
            if s.failed.load(SeqCst) || !lock(&s.lp).running() {
                continue;
            }
            self.tick_deadlines(s, now);
            if waiting.contains(&s.id) {
                let last = s.last_progress.load(SeqCst);
                self.feed(s, LoopInput::Tick);
                s.last_progress.store(last.max(now), SeqCst);
                // A wake that is due has ticked the loop.
                lock(&self.state)
                    .wakes
                    .retain(|id, at| id != &s.id || *at > now);
                continue;
            }
            let hang = s.cfg.preset.policy.hang_ms;
            if now.saturating_sub(s.last_progress.load(SeqCst)) > hang {
                // A model that stopped answering is a model error, not a
                // fault of the session: its request is cancelled and the
                // loop treats it as any failed request.
                let silent = std::mem::take(&mut *lock(&s.tokens));
                if !silent.is_empty() {
                    // As `stop_work` does: nothing more the old streams
                    // deliver reaches the loop.
                    s.gen.fetch_add(1, SeqCst);
                    for (step, token) in silent {
                        token.cancel();
                        let error = ErrorInfo {
                            transient: true,
                            ..ErrorInfo::new(
                                runtime::errors::MODEL_TIMEOUT,
                                "The model stopped answering.",
                            )
                        };
                        self.feed(s, LoopInput::ModelError { step, error });
                    }
                    continue;
                }
                // So is a tool call that stopped answering: the model
                // reads the timeout and goes on.
                if self.time_out_calls(s) {
                    continue;
                }
                let err = ErrorInfo::new(
                    "loop.hang",
                    "The session stopped responding and was stopped.",
                );
                self.feed(s, LoopInput::Fail(err));
                s.failed.store(true, SeqCst);
            } else {
                // Deadlines do not count as progress.
                let last = s.last_progress.load(SeqCst);
                self.feed(s, LoopInput::Tick);
                s.last_progress.store(last, SeqCst);
            }
        }
        self.live.flush(now);
        let mut slots = slots;
        for s in self.notices() {
            if !slots.iter().any(|o| Arc::ptr_eq(o, &s)) {
                slots.push(s);
            }
        }
        for s in slots {
            let me = self.clone();
            self.deps
                .spawner
                .spawn(Box::pin(async move { me.flush(&s).await }));
        }
    }
}

/// The tool a call was made to, from its `tool.call` audit record.
fn called(audit: &[AuditRecord], session: &SessionId, call: &CallId) -> Option<String> {
    audit
        .iter()
        .rev()
        .find(|a| a.kind == "tool.call" && &a.session == session && a.call.as_ref() == Some(call))
        .map(|a| a.detail.clone())
}
