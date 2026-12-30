// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A helper spends its parent's turn (AGT-06.5): what helpers used goes
//! toward the parent's turn limits, so the next helper's share is cut
//! from what is truly left, and a helper's step that takes the parent's
//! turn to a limit ends that turn once the call's result is written.

use super::CallKey;
use crate::exec::lock;
use crate::host::{Inner, Slot};
use harness_core::*;
use harness_policy::{Limits, Meter};

/// The turn the call `call` of `events` belongs to.
pub(super) fn turn_of(events: &[SessionEvent], call: &CallId) -> Option<TurnId> {
    events.iter().find_map(|e| match &e.event {
        Event::ToolCall(c) if &c.call == call => e.turn.clone(),
        _ => None,
    })
}

/// What a turn used itself: when it started, its steps and its usage.
pub(super) struct Used {
    pub(super) started: Option<Millis>,
    pub(super) steps: u64,
    pub(super) usage: Usage,
}

/// What `turn` of `events` used itself, helpers left out.
pub(super) fn turn_used(events: &[SessionEvent], turn: Option<&TurnId>) -> Used {
    let mine = || {
        events
            .iter()
            .filter(|e| turn.is_some() && e.turn.as_ref() == turn)
    };
    Used {
        started: mine()
            .find(|e| matches!(e.event, Event::TurnStart(_)))
            .map(|e| e.at),
        steps: mine()
            .filter(|e| e.event.type_name() == "step.start")
            .count() as u64,
        usage: mine().fold(Usage::default(), |sum, e| match &e.event {
            Event::StepEnd(StepEnd { usage: Some(u), .. }) => sum.plus(*u),
            _ => sum,
        }),
    }
}

/// What the helpers of `slot` used in `turn`.
pub(super) fn helped(slot: &Slot, turn: Option<&TurnId>) -> Usage {
    match &*lock(&slot.helped) {
        Some((t, u)) if Some(t) == turn => *u,
        _ => Usage::default(),
    }
}

impl Inner {
    /// A helper's step used `usage`: it goes toward the turn of every
    /// parent up the tree, and each parent whose turn limit it reaches has
    /// its turn stopped once its call's result is written.
    pub(super) fn charge_turns(&self, key: &CallKey, usage: &Usage, now: Millis) {
        let mut up = Some(key.clone());
        while let Some(key) = up.take() {
            let Some(parent) = self.slot(&key.0) else {
                return;
            };
            if let Some(hit) = charge(&parent, &key.1, usage, now) {
                self.helpers.hold_hit(key, hit);
            }
            let meta = lock(&parent.meta);
            up = (meta.parent.as_ref()).map(|p| (p.session.clone(), p.call.clone()));
        }
    }
}

/// Charge `usage` to the turn of `call` in `parent`; the hit when that
/// turn reached a limit.
fn charge(parent: &Slot, call: &CallId, usage: &Usage, now: Millis) -> Option<BudgetHit> {
    let lp = lock(&parent.lp);
    let turn = turn_of(lp.events(), call)?;
    {
        let mut helped = lock(&parent.helped);
        let sum = helped
            .take()
            .filter(|(t, _)| t == &turn)
            .map_or(*usage, |(_, u)| u.plus(*usage));
        *helped = Some((turn.clone(), sum));
    }
    turn_hit(parent, lp.events(), &turn, now)
}

/// The hit when `turn` of `parent`, its own usage and its helpers'
/// together, reached a token or cost limit.
fn turn_hit(
    parent: &Slot,
    events: &[SessionEvent],
    turn: &TurnId,
    now: Millis,
) -> Option<BudgetHit> {
    let own = turn_used(events, Some(turn)).usage;
    let mut meter = Meter::start(now);
    meter.add(&own.plus(helped(parent, Some(turn))));
    let limits = Limits {
        tokens: parent.cfg.limits.tokens,
        cost_micros: parent.cfg.limits.cost_micros,
        ..Limits::default()
    };
    meter.check(&limits, now)
}

impl Inner {
    /// A step of `slot` ended in a turn its helpers spent in: the hit when
    /// the turn, with what they used, reached a limit. The parent's own
    /// check before its next step does not see its helpers.
    pub(crate) fn helped_hit(&self, slot: &Slot, saved: &[SessionEvent]) -> Option<BudgetHit> {
        let turn = saved.iter().rev().find_map(|e| match &e.event {
            Event::StepEnd(_) => e.turn.clone(),
            _ => None,
        })?;
        lock(&slot.helped).as_ref().filter(|(t, _)| t == &turn)?;
        let lp = lock(&slot.lp);
        turn_hit(slot, lp.events(), &turn, self.now())
    }
}
