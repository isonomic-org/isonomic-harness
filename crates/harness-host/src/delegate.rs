// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Helpers in the host (`docs/agents.md`): [`HostHelpers`] runs the helper
//! of a `delegate_task` call as a stored session of class `delegated` and
//! waits for its turn to end. It keeps the helpers that run, by the call
//! that started each, so the counts, the cancel cascade, `stop_child` and
//! the progress on the parent's stream all read one registry. Only this
//! module creates a session of class `delegated`.

mod budget;
mod narrow;
mod run;
mod stop;

use crate::agent_types::ChildProgress;
use crate::exec::lock;
use crate::host::{Inner, Slot};
use harness_core::future::BoxFuture;
use harness_core::*;
use harness_toolkit::agents::{AgentsKit, HelperEnd, HelperRefusal, HelperRequest, Helpers};
use harness_tools::Tool;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex, Weak};
use std::task::Waker;

/// The preset a helper runs on: the built-in `delegate` (helper kinds,
/// a later tier, would pick one here).
pub(crate) fn child_preset() -> PresetId {
    PresetId::from("delegate")
}

/// The `delegate_task` call a helper runs for: the parent session and
/// the call.
pub(crate) type CallKey = (SessionId, CallId);

/// A helper that runs.
pub(crate) struct Run {
    /// Its session, once created.
    pub(crate) child: Option<SessionId>,
    /// The session at the top of its tree.
    pub(crate) root: SessionId,
    /// Its title, for the person.
    pub(crate) title: String,
    /// When it started.
    pub(crate) started: Millis,
    /// Serialize the first input with a stop, without holding the registry
    /// while feeding the loop. True once the task has been submitted.
    submitted: Arc<Mutex<bool>>,
    /// The person stopped it.
    pub(crate) stopped: bool,
    /// Its turn ended.
    pub(crate) ended: bool,
    /// The call waiting for it.
    pub(crate) waker: Option<Waker>,
}

/// The host's [`Helpers`].
pub(crate) struct HostHelpers {
    host: Weak<Inner>,
    pub(crate) runs: Mutex<BTreeMap<CallKey, Run>>,
    /// Parents' budgets a helper's usage ran out, by the call: each stops
    /// the parent's turn once the call's result is written.
    pub(crate) hits: Mutex<BTreeMap<CallKey, BudgetHit>>,
}

impl HostHelpers {
    /// The helpers of the host behind `host`.
    pub(crate) fn new(host: Weak<Inner>) -> Arc<Self> {
        Arc::new(Self {
            host,
            runs: Mutex::default(),
            hits: Mutex::default(),
        })
    }

    /// The `agents` kit's tool over these helpers.
    pub(crate) fn tools(self: &Arc<Self>) -> Vec<Arc<dyn Tool>> {
        AgentsKit::new(self.clone()).tools()
    }

    /// The session at the top of `session`'s tree.
    fn root_of(runs: &BTreeMap<CallKey, Run>, session: &SessionId) -> SessionId {
        let parent = runs.values().find(|r| r.child.as_ref() == Some(session));
        parent.map_or_else(|| session.clone(), |r| r.root.clone())
    }

    /// The helpers that run under `parent`, as (call, child), deepest
    /// first: those of its helpers before its own.
    pub(crate) fn under(&self, parent: &SessionId) -> Vec<(CallKey, SessionId)> {
        let runs = lock(&self.runs);
        let mut out = Vec::new();
        let mut level: Vec<SessionId> = vec![parent.clone()];
        while !level.is_empty() {
            let found: Vec<(CallKey, SessionId)> = runs
                .iter()
                .filter(|(k, _)| level.contains(&k.0))
                .filter_map(|(k, r)| Some((k.clone(), r.child.clone()?)))
                .collect();
            level = found.iter().map(|(_, c)| c.clone()).collect();
            out.splice(0..0, found);
        }
        out
    }

    /// A parent's budget ran out with this call's helper: kept for when
    /// its result is written.
    fn hold_hit(&self, key: CallKey, hit: BudgetHit) {
        lock(&self.hits).entry(key).or_insert(hit);
    }

    /// The budget hit held for one of these results of `session`.
    pub(crate) fn hit_for(
        &self,
        session: &SessionId,
        events: &[SessionEvent],
    ) -> Option<BudgetHit> {
        let mut hits = lock(&self.hits);
        events.iter().find_map(|e| match &e.event {
            Event::ToolResult(r) => hits.remove(&(session.clone(), r.call.clone())),
            _ => None,
        })
    }
}

impl Helpers for HostHelpers {
    fn run<'a>(
        &'a self,
        request: HelperRequest,
    ) -> BoxFuture<'a, Result<HelperEnd, HelperRefusal>> {
        Box::pin(async move {
            let Some(me) = self.host.upgrade() else {
                return Err(HelperRefusal::Failed("The app is stopping.".into()));
            };
            me.run_helper(request).await
        })
    }
}

impl Inner {
    /// Events of a helper were saved: its parent's call is still at work
    /// (no hang), its usage goes on the parent's meter, the parent's
    /// subscribers see its progress, and a turn end wakes the call.
    pub(crate) fn helper_saved(self: &Arc<Self>, slot: &Arc<Slot>, events: &[SessionEvent]) {
        let Some(key) = lock(&slot.meta)
            .parent
            .as_ref()
            .map(|p| (p.session.clone(), p.call.clone()))
        else {
            return;
        };
        let now = self.now();
        let mut up = Some(key.0.clone());
        while let Some(s) = up.take().and_then(|id| self.slot(&id)) {
            s.last_progress.store(now, SeqCst);
            up = lock(&s.meta).parent.as_ref().map(|p| p.session.clone());
        }
        let Some(parent) = self.slot(&key.0) else {
            return;
        };
        for e in events {
            match &e.event {
                Event::StepEnd(StepEnd { usage: Some(u), .. }) => {
                    let hit = {
                        let mut m = lock(&parent.meter);
                        m.add(u);
                        m.check(&self.cfg.session_limits, now)
                    };
                    if let Some(hit) = hit {
                        self.helpers.hold_hit(key.clone(), hit);
                    }
                    self.charge_turns(&key, u, now);
                    self.progress(slot, &parent, &key);
                }
                Event::TurnEnd(_) => {
                    let mut runs = lock(&self.helpers.runs);
                    if let Some(r) = runs.get_mut(&key) {
                        r.ended = true;
                        r.waker.take().into_iter().for_each(Waker::wake);
                    }
                }
                _ => {}
            }
        }
    }

    /// Publish a helper's progress on its parent's stream.
    fn progress(&self, child: &Slot, parent: &Slot, key: &CallKey) {
        let (title, started) = {
            let runs = lock(&self.helpers.runs);
            let Some(r) = runs.get(key) else { return };
            (r.title.clone(), r.started)
        };
        let (steps, used) = {
            let lp = lock(&child.lp);
            let steps = lp
                .events()
                .iter()
                .filter(|e| e.event.type_name() == "step.start");
            (
                steps.count() as u64,
                crate::watch::used(&child.id, lp.events()),
            )
        };
        parent.hub.child(ChildProgress {
            child: child.id.clone(),
            call: key.1.clone(),
            title,
            steps,
            tokens: used.input_tokens + used.output_tokens,
            elapsed_ms: self.now().saturating_sub(started),
        });
    }
}
