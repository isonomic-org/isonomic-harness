// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The wrap-up reply. When the step limit ends a turn whose last reply
//! called tools, the person would be left with results and no answer. A
//! preset with `limits.wrap_up` gives such a turn one more short reply
//! that may call no tool: a notice in the log asks for it, and the turn
//! then ends with its step budget, however that reply went.
//!
//! A helper gets it always, at its step or wall limit (its grace step,
//! AGT-06.4): the notice tells it to report, and the request offers no
//! tool and at most [`GRACE_TOKENS`] of output.

/// The most output tokens of a helper's grace step.
pub(crate) const GRACE_TOKENS: u32 = 1024;

use crate::machine::{Session, Step};
use crate::*;
use harness_tools::ToolDone;

impl Session {
    /// Whether the budget `hit` before a reply step earns a wrap-up: the
    /// step limit, and no other, was reached after a step of this turn
    /// that called tools.
    pub(crate) fn wraps_up(&self, hit: &BudgetHit) -> bool {
        let Some(t) = self.turn.as_ref() else {
            return false;
        };
        if self.helper() {
            return t.wrap_up.is_none()
                && matches!(hit.kind, BudgetKind::Steps | BudgetKind::WallTime)
                && t.meter.check(&self.grace_limits(), self.now).is_none();
        }
        let others = Limits {
            steps: None,
            ..self.cfg.limits
        };
        self.cfg.preset.wrap_up
            && hit.kind == BudgetKind::Steps
            && t.wrap_up.is_none()
            && t.steps > 0
            && t.meter.check(&others, self.now).is_none()
    }

    /// A helper: its step and wall limits end in a grace step (AGT-06.4).
    pub(crate) fn helper(&self) -> bool {
        self.cfg.preset.class == SessionClass::Delegated
    }

    /// The limits a wrap-up reply is held to: not the step limit, and in
    /// a helper not the wall time either.
    pub(crate) fn grace_limits(&self) -> Limits {
        let helper = self.helper();
        Limits {
            steps: None,
            wall_ms: self.cfg.limits.wall_ms.filter(|_| !helper),
            ..self.cfg.limits
        }
    }

    /// Writes the notice and marks the turn: the next reply step is its
    /// wrap-up.
    pub(crate) fn begin_wrap_up(&mut self, hit: BudgetHit) {
        if let Some(t) = self.turn.as_mut() {
            t.wrap_up = Some(hit);
        }
        self.emit(
            None,
            Event::System(System {
                untrusted: false,
                memory_layout: None,
                origin: SystemOrigin::Notice,
                memory: Vec::new(),
                memory_policy: None,
                text: match self.helper() {
                    true => crate::notice::OUT_OF_ROOM.into(),
                    false => runtime::WRAP_UP_NOTICE.into(),
                },
                context: None,
            }),
        );
    }

    /// The open turn is on its wrap-up reply.
    pub(crate) fn wrapping_up(&self) -> bool {
        self.turn.as_ref().is_some_and(|t| t.wrap_up.is_some())
    }

    /// The calls of a wrap-up reply: recorded, and answered at once with
    /// no policy check, no approval and no run. Then the turn ends.
    pub(crate) fn wrap_up_calls(&mut self, step: Step) {
        let refused = ToolDone::error(runtime::errors::TOOL_NOT_NOW, runtime::NO_CALL_NOW);
        self.refuse_calls(&step, &refused, false);
        self.end_step(step.id, StepOutcome::Complete, Some(step.usage));
        self.end_turn(TurnStop::Done, None, None, None);
    }
}

/// The reason of a turn a budget ended.
pub(crate) fn budget_reason(hit: &BudgetHit) -> String {
    format!("The turn reached its {:?} budget.", hit.kind).to_lowercase()
}
