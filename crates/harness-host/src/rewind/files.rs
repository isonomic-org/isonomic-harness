// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A rewind's work on files and processes: what the turns after the
//! boundary changed, the walk that puts it back newest first (each undo
//! kept under the rewind, so the rewind can be undone), and the
//! background processes they started.

use crate::exec::lock;
use crate::files_undo::undone_by_model;
use crate::host::{Inner, Slot};
use crate::types::HostError;
use crate::{KeptChange, KeptWhy};
use harness_core::kits::files_errors as code;
use harness_core::*;
use harness_toolkit::files::{ChangeId, FsError};
use std::collections::BTreeSet;
use std::sync::Arc;

/// What the turns from the boundary on did.
pub(super) struct Plan {
    /// The session that made them.
    session: SessionId,
    /// The changes that can be put back, newest first: call and path.
    changes: Vec<(CallId, String)>,
    /// The background processes they started.
    processes: Vec<String>,
    /// Calls that changed something and kept nothing to put back.
    pub(super) not_reversible: u32,
}

/// What a walk did.
pub(super) struct Walk {
    pub(super) undone: Vec<CallId>,
    pub(super) kept: Vec<KeptChange>,
}

/// The effects that make a call without a kept copy not reversible.
const CHANGING: [Effect; 3] = [
    Effect::ModifiesData,
    Effect::ExecutesCode,
    Effect::ActsOutward,
];

impl Plan {
    /// The plan of a rewind to before `before`, leaving out the calls in
    /// `undone` (put back already). `NotFound` when `before` is not a turn
    /// of the log.
    pub(super) fn of(
        events: &[SessionEvent],
        before: &TurnId,
        undone: &BTreeSet<CallId>,
    ) -> Result<Plan, HostError> {
        let start = events
            .iter()
            .position(|e| e.turn.as_ref() == Some(before) && matches!(e.event, Event::TurnStart(_)))
            .ok_or(HostError::NotFound)?;
        let after = &events[start..];
        let by_model: BTreeSet<CallId> = undone_by_model(events).collect();
        let mut plan = Plan {
            session: events[start].session.clone(),
            changes: Vec::new(),
            processes: Vec::new(),
            not_reversible: 0,
        };
        for e in after {
            let Event::ToolResult(r) = &e.event else {
                continue;
            };
            if r.outcome != ToolOutcome::Ok {
                continue;
            }
            if let Some(p) = r.meta_str("process") {
                plan.processes.push(p.to_owned());
            }
            let effects = after.iter().find_map(|c| match &c.event {
                Event::ToolCall(c) if c.call == r.call => Some(c.effects.clone()),
                _ => None,
            });
            match (r.meta_str("pre_image"), r.meta_str("path")) {
                (Some(_), Some(path)) => {
                    let gone = undone.contains(&r.call) || by_model.contains(&r.call);
                    if !gone {
                        plan.changes.push((r.call.clone(), path.to_owned()));
                    }
                }
                _ if effects.is_some_and(|f| f.iter().any(|x| CHANGING.contains(x))) => {
                    plan.not_reversible += 1;
                }
                _ => {}
            }
        }
        plan.changes.reverse();
        Ok(plan)
    }
}

impl Walk {
    /// A rewind of the conversation alone: every change is kept.
    pub(super) fn not_requested(plan: &Plan) -> Walk {
        let kept = plan.changes.iter().map(|(call, path)| KeptChange {
            call: call.clone(),
            path: path.clone(),
            why: KeptWhy::NotRequested,
        });
        Walk {
            undone: Vec::new(),
            kept: kept.collect(),
        }
    }

    /// Take one undo's answer: undone, kept with why, or the error that
    /// stops the walk.
    fn take(
        &mut self,
        call: &CallId,
        path: &str,
        done: Result<(), FsError>,
    ) -> Result<(), HostError> {
        let why = match done {
            Ok(()) => {
                self.undone.push(call.clone());
                return Ok(());
            }
            Err(e) if e.code == code::CHANGED_SINCE || e.code == code::UNDO_CONFLICT => {
                KeptWhy::ChangedSince
            }
            Err(e) if e.code == code::NOT_FOUND || e.code == code::NOT_UNDOABLE => {
                KeptWhy::NoLongerThere
            }
            Err(e) => {
                return Err(HostError::Tool {
                    code: e.code.into(),
                    message: e.message,
                })
            }
        };
        self.kept.push(KeptChange {
            call: call.clone(),
            path: path.to_owned(),
            why,
        });
        Ok(())
    }
}

/// The change a rewind's undo of `call` is kept under.
fn under(session: &SessionId, rewind: &str, call: &CallId) -> ChangeId {
    ChangeId {
        session: session.clone(),
        call: CallId::from(format!("{rewind}:{call}").as_str()),
    }
}

/// The path a log's ok result of `call` names.
fn path_in(events: &[SessionEvent], call: &CallId) -> Option<String> {
    events.iter().find_map(|e| match &e.event {
        Event::ToolResult(r) if &r.call == call => r.meta_str("path").map(str::to_owned),
        _ => None,
    })
}

impl Inner {
    /// The calls of `session` whose changes were put back already: by the
    /// person's undo, or by a rewind of the files not undone since.
    pub(super) fn undone_in(&self, session: &SessionId) -> BTreeSet<CallId> {
        let mut out: BTreeSet<CallId> = (lock(&self.state).undone.iter())
            .filter(|(s, _)| s == session)
            .map(|(_, c)| c.clone())
            .collect();
        let Some(slot) = self.slot(session) else {
            return out;
        };
        let lp = lock(&slot.lp);
        let rewinds = lp.events().iter().filter_map(|e| match &e.event {
            Event::Rewound(r) => Some(r),
            _ => None,
        });
        let rewinds: Vec<&Rewound> = rewinds.collect();
        for r in rewinds.iter().filter(|r| r.undoes.is_none()) {
            let back = rewinds
                .iter()
                .any(|u| u.undoes.as_deref() == Some(&r.rewind));
            if !back {
                out.extend(r.undone.iter().cloned());
            }
        }
        out
    }

    /// The plan's changes put back newest first, each kept under
    /// `(session, rewind)` when given; without, only checked. An error
    /// stops the walk and comes with what it did until then.
    pub(super) async fn walk(
        &self,
        app: &AppId,
        plan: &Plan,
        keep: Option<&(SessionId, String)>,
    ) -> Result<Walk, (Walk, HostError)> {
        let mut walk = Walk {
            undone: Vec::new(),
            kept: Vec::new(),
        };
        let Some(kit) = self.files() else {
            return Ok(walk);
        };
        // In a preview nothing is undone, so a newer change of the same
        // path that the walk would undo first still holds this one back:
        // that refusal is not counted.
        let mut cleared: BTreeSet<&str> = BTreeSet::new();
        for (call, path) in &plan.changes {
            let by = ChangeId {
                session: plan.session.clone(),
                call: call.clone(),
            };
            let done = match keep {
                Some((s, rewind)) => {
                    let to = under(s, rewind, call);
                    kit.fs().undo_keep(app, &by, &to, false).await
                }
                None => match kit.fs().undo_check(app, &by).await {
                    Err(e) if e.code == code::CHANGED_SINCE && cleared.contains(path.as_str()) => {
                        Ok(())
                    }
                    other => other,
                },
            };
            if done.is_ok() {
                cleared.insert(path);
            }
            if let Err(e) = walk.take(call, path, done) {
                return Err((walk, e));
            }
        }
        Ok(walk)
    }

    /// Put back what rewind `was` undid, newest first, keeping each under
    /// rewind `id` of the same session.
    pub(super) async fn walk_back(
        &self,
        slot: &Arc<Slot>,
        was: &Rewound,
        id: &str,
    ) -> Result<Walk, HostError> {
        let mut walk = Walk {
            undone: Vec::new(),
            kept: Vec::new(),
        };
        let Some(kit) = self.files() else {
            return Ok(walk);
        };
        let mut logs = vec![lock(&slot.lp).events().to_vec()];
        if let Some(from) = was.from.as_ref().and_then(|f| self.slot(f)) {
            logs.push(lock(&from.lp).events().to_vec());
        }
        for call in was.undone.iter().rev() {
            let path = logs
                .iter()
                .find_map(|l| path_in(l, call))
                .unwrap_or_default();
            let by = under(&slot.id, &was.rewind, call);
            let to = under(&slot.id, id, call);
            let done = kit.fs().undo_keep(&slot.app, &by, &to, false).await;
            walk.take(call, &path, done)?;
        }
        Ok(walk)
    }

    /// How many of the plan's processes still run.
    pub(super) fn running_since(&self, slot: &Slot, plan: &Plan) -> u32 {
        let Some(shell) = self.shell() else {
            return 0;
        };
        let running = shell.backend().processes(&slot.id);
        let n = (plan.processes.iter()).filter(|p| running.iter().any(|r| &&r.id == p));
        u32::try_from(n.count()).unwrap_or(u32::MAX)
    }

    /// Stop the plan's processes that still run; how many were stopped.
    pub(super) async fn stop_since(&self, slot: &Slot, plan: &Plan) -> u32 {
        let Some(shell) = self.shell() else {
            return 0;
        };
        let running = shell.backend().processes(&slot.id);
        let mut stopped = 0;
        for p in plan.processes.iter() {
            if !running.iter().any(|r| &r.id == p) {
                continue;
            }
            if shell.backend().stop(&slot.id, p).await.is_ok() {
                shell.stopped(&slot.id, p);
                stopped += 1;
            }
        }
        stopped
    }
}
