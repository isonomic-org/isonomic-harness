// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Running one helper: the checks in order (off, depth, how many at once,
//! how many this turn), the helper's session (its preset, tools, limits
//! and flags all cut from the parent's), its task, the wait for its turn,
//! and what it hands back.

use super::budget::{helped, turn_of, turn_used};
use super::{CallKey, HostHelpers, Run};
use crate::exec::lock;
use crate::host::{Inner, Slot};
use crate::purge::Read;
use harness_core::kits::agents::errors;
use harness_core::*;
use harness_loop::{check_delegation, code_of, depth_limit, depth_of, Delegation};
use harness_loop::{Input as LoopInput, Session};
use harness_policy::{child_limits, ChildRule, Limits};
use harness_toolkit::agents::HelperStop;
use harness_toolkit::agents::{child_tools, report_cap, HelperEnd, HelperRefusal, HelperRequest};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;
use std::task::Poll;

/// The cap of a result when the session has none.
const RESULT_CAP: usize = 16_384;

fn failed(why: &str) -> HelperRefusal {
    HelperRefusal::Failed(why.into())
}

/// What a helper starts with, worked out from its parent.
struct Plan {
    depth: u32,
    limits: Limits,
    tools: Vec<ToolSpec>,
    flags: StartFlags,
    max_depth: u32,
}

/// Takes the run out of the registry however the wait ends: a call that
/// was cancelled or dropped leaves no helper working.
struct Held {
    me: Arc<Inner>,
    key: CallKey,
}

impl Drop for Held {
    fn drop(&mut self) {
        let run = lock(&self.me.helpers.runs).remove(&self.key);
        let Some(Run {
            child: Some(child),
            ended: false,
            ..
        }) = run
        else {
            return;
        };
        if let Some(slot) = self.me.slot(&child) {
            let me = self.me.clone();
            me.feed(&slot, LoopInput::Cancel);
            let flush = async move { me.flush(&slot).await };
            self.me.deps.spawner.spawn(Box::pin(flush));
        }
    }
}

/// The parent's turn limits left: what the turn of `call` used so far,
/// its own steps and its helpers' usage both.
fn turn_left(parent: &Slot, events: &[SessionEvent], call: &CallId, now: Millis) -> Limits {
    let turn = turn_of(events, call);
    let own = turn_used(events, turn.as_ref());
    let used = own.usage.plus(helped(parent, turn.as_ref()));
    let started = own.started.unwrap_or(now);
    let limits = &parent.cfg.limits;
    let left = |l: Option<u64>, u: u64| l.map(|l| l.saturating_sub(u));
    Limits {
        tokens: left(limits.tokens, used.input_tokens + used.output_tokens),
        steps: left(limits.steps, own.steps),
        wall_ms: left(limits.wall_ms, now.saturating_sub(started)),
        cost_micros: left(limits.cost_micros, used.cost_micros.unwrap_or(0)),
    }
}

/// Helpers the turn of `call` started: results that name one.
fn started_in_turn(events: &[SessionEvent], call: &CallId) -> usize {
    let turn = turn_of(events, call);
    let named = |r: &ToolResult| r.meta.as_ref().is_some_and(|m| m.get("child").is_some());
    let in_turn = events.iter().filter(|e| turn.is_some() && e.turn == turn);
    in_turn
        .filter(|e| matches!(&e.event, Event::ToolResult(r) if named(r)))
        .count()
}

/// The text of the last reply `events` hold.
fn last_reply(events: &[SessionEvent]) -> Option<String> {
    let reply = events.iter().rev().find_map(|e| match &e.event {
        Event::Assistant(a) => Some(&a.content),
        _ => None,
    })?;
    let text: Vec<&str> = reply
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let text = text.concat();
    (!text.trim().is_empty()).then_some(text)
}

/// How the helper's turn ended, as the parent reads it.
fn stop_of(end: Option<&TurnEnd>, stopped: bool) -> HelperStop {
    let Some(end) = end else {
        return if stopped {
            HelperStop::Stopped
        } else {
            HelperStop::Failed
        };
    };
    match (&end.stop, end.budget.as_ref().map(|b| &b.kind)) {
        (TurnStop::Done, _) => HelperStop::Done,
        (TurnStop::Budget, Some(BudgetKind::Steps)) => HelperStop::Steps,
        (TurnStop::Budget, Some(BudgetKind::WallTime)) => HelperStop::Wall,
        (TurnStop::Budget, _) => HelperStop::Tokens,
        (TurnStop::Cancelled, _) if stopped => HelperStop::Stopped,
        (TurnStop::Cancelled | TurnStop::Interrupted, _) => HelperStop::Cancelled,
        _ => HelperStop::Failed,
    }
}

impl Inner {
    /// Run the helper of `req` and wait for its turn to end.
    pub(crate) async fn run_helper(
        self: &Arc<Self>,
        req: HelperRequest,
    ) -> Result<HelperEnd, HelperRefusal> {
        let parent = self.slot(&req.parent.session);
        let parent = parent.ok_or_else(|| failed("The session that asked is gone."))?;
        let key = (req.parent.session.clone(), req.parent.call.clone());
        let plan = self.admit_helper(&parent, &req, &key)?;
        let held = Held {
            me: self.clone(),
            key: key.clone(),
        };
        let delegation = Delegation {
            parent: req.parent.clone(),
            task: req.task.clone(),
            depth: plan.depth,
            tools: plan.tools.iter().map(|t| t.name.clone()).collect(),
            limits: plan.limits,
        };
        let parent_tools: Vec<String> = lock(&parent.registry)
            .all_specs()
            .into_iter()
            .map(|t| t.name)
            .collect();
        let checked = check_delegation(
            &delegation,
            plan.max_depth,
            &parent_tools,
            &parent.cfg.limits,
        );
        if let Err(e) = checked {
            return Err(failed(&format!("{}: {e:?}", code_of(&e))));
        }
        // Checked before the helper's session is stored: a refused call
        // leaves no session behind.
        let child = self.make_child(&parent, &req, &plan).await?;
        let submitted = lock(&self.helpers.runs)[&key].submitted.clone();
        {
            let mut submitted = lock(&submitted);
            // A stop during persistence has no running turn to cancel.
            let stopped = {
                let mut runs = lock(&self.helpers.runs);
                let run = runs.get_mut(&key).expect("held run");
                run.ended = run.stopped;
                run.stopped
            };
            if stopped {
                return Ok(self.helper_end(&parent, &child, &key));
            }
            let outs = self.feed(&child, LoopInput::Delegate { task: req.task });
            if outs
                .iter()
                .any(|o| matches!(o, harness_loop::Output::Refused(_)))
            {
                return Err(failed("The helper refused its task."));
            }
            *submitted = true;
        }
        self.notices_now();
        self.flush(&child).await;
        if child.failed.load(SeqCst) {
            return Err(failed("The helper could not start its turn."));
        }
        ended(&self.helpers, &key).await;
        let end = self.helper_end(&parent, &child, &key);
        drop(held);
        Ok(end)
    }

    /// The checks, in order; on success the run is held, so the counts of
    /// calls made at once see it.
    fn admit_helper(
        &self,
        parent: &Slot,
        req: &HelperRequest,
        key: &CallKey,
    ) -> Result<Plan, HelperRefusal> {
        let cfg = &parent.cfg;
        let offer =
            harness_core::offer::offer(cfg.profile.as_ref(), &cfg.preset.model.id, cfg.calls_tools);
        let max_depth = cfg.preset.policy.max_delegation_depth;
        let limit = depth_limit(max_depth);
        if limit == 0 || offer.helpers == 0 {
            return Err(HelperRefusal::Off);
        }
        let now = self.now();
        let (depth, flags, in_turn, left) = {
            let lp = lock(&parent.lp);
            let events = lp.events();
            let flags = lp.flags();
            let left = turn_left(parent, events, &key.1, now);
            let flags = StartFlags {
                private: flags.private,
                untrusted: flags.untrusted,
            };
            (
                depth_of(events),
                flags,
                started_in_turn(events, &key.1),
                left,
            )
        };
        if depth + 1 > limit {
            return Err(HelperRefusal::TooDeep { max: limit });
        }
        if left.tokens == Some(0) || left.cost_micros == Some(0) {
            return Err(failed("The turn has no budget left for a helper."));
        }
        let d = &cfg.preset.delegate;
        let at_once = (d.max_children as usize).min(offer.helpers);
        let mut runs = lock(&self.helpers.runs);
        let root = HostHelpers::root_of(&runs, &parent.id);
        if runs.values().filter(|r| r.root == root).count() >= at_once {
            return Err(HelperRefusal::TooMany {
                max: at_once as u32,
            });
        }
        let open = runs.keys().filter(|k| k.0 == parent.id).count();
        if in_turn + open >= d.max_per_turn as usize {
            return Err(HelperRefusal::Limit {
                max: d.max_per_turn,
            });
        }
        let rule = ChildRule {
            share_percent: d.share_percent,
            steps: u64::from(d.steps),
            wall_ms: d
                .wall_seconds
                .map_or(offer.helper_wall_ms, |s| u64::from(s) * 1_000),
        };
        let parent_specs = lock(&parent.registry).specs();
        runs.insert(
            key.clone(),
            Run {
                child: None,
                root,
                title: req.title.clone(),
                started: now,
                submitted: Arc::default(),
                stopped: false,
                ended: false,
                waker: None,
            },
        );
        Ok(Plan {
            depth: depth + 1,
            limits: child_limits(&cfg.limits, &left, &rule),
            tools: child_tools(&parent_specs),
            flags,
            max_depth,
        })
    }

    /// The helper's session: stored, with its parent's link, and held.
    async fn make_child(
        self: &Arc<Self>,
        parent: &Slot,
        req: &HelperRequest,
        plan: &Plan,
    ) -> Result<Arc<Slot>, HelperRefusal> {
        let at = self.removals();
        let id = super::child_preset();
        let stored = self.preset(&parent.app, &id, None);
        let p = stored
            .and_then(|s| s.preset)
            .ok_or_else(|| failed("No helper preset."))?;
        let p = super::narrow::narrowed(&p, &parent.cfg.preset);
        let id = self.new_id().await.map_err(|e| failed(&format!("{e:?}")))?;
        let now = self.now();
        let (profile, _, _, _) = crate::start::started(&parent.id, lock(&parent.lp).events());
        // The helper runs on the parent's model (AGT-01.5).
        let model = Some(parent.cfg.preset.model.id.clone());
        let principal = lock(&parent.lp)
            .events()
            .iter()
            .find_map(|e| match &e.event {
                Event::SessionStart(s) => Some(s.principal.clone()),
                _ => None,
            });
        let flagged = plan.flags.private || plan.flags.untrusted;
        let start = SessionStart {
            depth: plan.depth,
            flags: flagged.then_some(plan.flags),
            memory_off: false,
            outside_frame: self.cfg.start_fields,
            policy: (self.cfg.start_fields).then(|| crate::start::policy_of(&p.policy)),
            class: p.class.clone(),
            app: parent.app.clone(),
            principal: principal.ok_or_else(|| failed("The session that asked has no start."))?,
            preset: p.reference.clone(),
            parent: Some(req.parent.clone()),
            profile: profile.clone(),
            model: model.clone(),
            limits: plan.limits.recorded(),
            components: None,
        };
        let cfg = harness_loop::Config::new(p.clone(), profile, plan.tools.clone());
        let mut cfg = self.model_config(cfg, model.as_deref());
        cfg.limits = plan.limits;
        let (lp, outs) = Session::create(cfg.clone(), id.clone(), start, now);
        let meta = crate::start::new_meta(
            &id,
            parent.app.clone(),
            &p,
            model,
            Some(req.parent.clone()),
            now,
        );
        let slot = self.new_slot(meta, lp, cfg, false, &p, None);
        lock(&slot.outbox).extend(outs);
        let slot = self
            .admit(&id, slot, Read::Preset(at))
            .map_err(|e| failed(&format!("{e:?}")))?;
        let key = (req.parent.session.clone(), req.parent.call.clone());
        if let Some(r) = lock(&self.helpers.runs).get_mut(&key) {
            r.child = Some(id);
        }
        self.flush(&slot).await;
        if slot.failed.load(SeqCst) {
            return Err(failed("The helper session could not be saved."));
        }
        Ok(slot)
    }

    /// What the helper hands back, read from its log.
    fn helper_end(&self, parent: &Slot, child: &Slot, key: &CallKey) -> HelperEnd {
        let (stopped, running) = {
            let runs = lock(&self.helpers.runs);
            let stopped = runs.get(key).is_some_and(|r| r.stopped);
            let root = runs.get(key).map(|r| r.root.clone());
            (
                stopped,
                runs.values()
                    .filter(|r| Some(&r.root) == root.as_ref())
                    .count(),
            )
        };
        let room = {
            let lp = lock(&parent.lp);
            let last = lp.events().iter().rev().find_map(|e| match &e.event {
                Event::StepEnd(StepEnd { usage: Some(u), .. }) => Some(u.input_tokens),
                _ => None,
            });
            let window = parent.cfg.context_tokens.unwrap_or(0);
            (window.saturating_sub(last.unwrap_or(0)) as usize).saturating_mul(4)
        };
        let cap = report_cap(parent.result_cap.unwrap_or(RESULT_CAP), room, running);
        let lp = lock(&child.lp);
        let events = lp.events();
        let end = events.iter().rev().find_map(|e| match &e.event {
            Event::TurnEnd(t) => Some(t),
            _ => None,
        });
        let denied = events.iter().filter(|e| match &e.event {
            Event::ToolResult(r) => r
                .error
                .as_ref()
                .is_some_and(|x| x.code == errors::NEEDS_PERSON),
            _ => false,
        });
        HelperEnd {
            child: child.id.clone(),
            stop: stop_of(end, stopped),
            reply: last_reply(events),
            steps: end.map_or(0, |t| u64::from(t.steps)),
            usage: end.map_or_else(Usage::default, |t| t.usage),
            needed_person: denied.count() as u32,
            cap,
        }
    }
}

/// Wait until the turn of the helper of `key` ends, or its run is gone.
async fn ended(helpers: &HostHelpers, key: &CallKey) {
    std::future::poll_fn(|cx| {
        let mut runs = lock(&helpers.runs);
        match runs.get_mut(key) {
            Some(r) if !r.ended => {
                r.waker = Some(cx.waker().clone());
                Poll::Pending
            }
            _ => Poll::Ready(()),
        }
    })
    .await
}
