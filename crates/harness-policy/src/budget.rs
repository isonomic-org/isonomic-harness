// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Budgets: tokens, steps, wall time and cost. A budget is checked before a
//! step starts, so a turn stops cleanly between steps. The host keeps one
//! meter per turn, per session and per app, each with its own limits.

use harness_core::*;

/// Budget limits for one scope (a turn, a session or an app); `None` is
/// unlimited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    /// Tokens (input plus output).
    pub tokens: Option<u64>,
    /// Model steps.
    pub steps: Option<u64>,
    /// Wall time since the scope started, in milliseconds.
    pub wall_ms: Option<u64>,
    /// Cost, in micro-units.
    pub cost_micros: Option<u64>,
}

impl From<StartLimits> for Limits {
    fn from(l: StartLimits) -> Self {
        Limits {
            tokens: l.tokens,
            steps: l.steps,
            wall_ms: l.wall_ms,
            cost_micros: l.cost_micros,
        }
    }
}

impl Limits {
    /// These limits as `session.start` records them; `None` when none is
    /// set, so a session without limits of its own records nothing.
    pub fn recorded(&self) -> Option<StartLimits> {
        let l = StartLimits {
            tokens: self.tokens,
            steps: self.steps,
            wall_ms: self.wall_ms,
            cost_micros: self.cost_micros,
        };
        (!l.is_empty()).then_some(l)
    }

    /// The tighter of two limit sets: each limit is the smaller. An app may
    /// only tighten its preset's defaults this way.
    pub fn tighten(&self, other: &Limits) -> Limits {
        let min = Self::smaller;
        Limits {
            tokens: min(self.tokens, other.tokens),
            steps: min(self.steps, other.steps),
            wall_ms: min(self.wall_ms, other.wall_ms),
            cost_micros: min(self.cost_micros, other.cost_micros),
        }
    }
}

/// How a helper's limits are cut from its parent's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChildRule {
    /// The share of the parent's turn limits a helper may use, 5 to 100.
    pub share_percent: u32,
    /// The most steps of a helper.
    pub steps: u64,
    /// The most wall time of a helper, in milliseconds.
    pub wall_ms: u64,
}

/// A helper's limits. `parent` is the parent's turn limits, `left` what the
/// parent's turn has left of each. The result is never looser than either.
pub fn child_limits(parent: &Limits, left: &Limits, rule: &ChildRule) -> Limits {
    let share = u64::from(rule.share_percent);
    let part = |limit: Option<u64>, left: Option<u64>| {
        let cut = limit.map(|l| l.saturating_mul(share) / 100);
        Limits::smaller(cut, left.filter(|_| limit.is_some()))
    };
    let steps = match parent.steps {
        None => rule.steps,
        Some(p) => {
            let cut = p.saturating_mul(share).div_ceil(100);
            let fewest = rule.steps.min(cut).min(left.steps.unwrap_or(u64::MAX));
            fewest.max(1)
        }
    };
    let wall_ms = match parent.wall_ms {
        None => rule.wall_ms,
        Some(_) => rule.wall_ms.min(left.wall_ms.unwrap_or(u64::MAX)),
    };
    Limits {
        tokens: part(parent.tokens, left.tokens),
        steps: Some(steps),
        wall_ms: Some(wall_ms),
        cost_micros: part(parent.cost_micros, left.cost_micros),
    }
}

impl Limits {
    /// The smaller of two limits, either absent meaning none.
    fn smaller(a: Option<u64>, b: Option<u64>) -> Option<u64> {
        match (a, b) {
            (Some(x), Some(y)) => Some(x.min(y)),
            (x, None) | (None, x) => x,
        }
    }
}

/// What a scope has used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Meter {
    /// Tokens used.
    pub tokens: u64,
    /// Steps started.
    pub steps: u64,
    /// Cost so far.
    pub cost_micros: u64,
    /// When the scope started.
    pub started_at: Millis,
}

impl Meter {
    /// A meter for a scope starting now.
    pub fn start(now: Millis) -> Self {
        Self {
            started_at: now,
            ..Self::default()
        }
    }

    /// A step started.
    pub fn step(&mut self) {
        self.steps = self.steps.saturating_add(1);
    }

    /// A request used this much. The counts come from the model endpoint:
    /// the meter stops at `u64::MAX`, which every limit has reached, rather
    /// than overflowing or wrapping below the limit.
    pub fn add(&mut self, usage: &Usage) {
        let tokens = usage.input_tokens.saturating_add(usage.output_tokens);
        self.tokens = self.tokens.saturating_add(tokens);
        self.cost_micros = self
            .cost_micros
            .saturating_add(usage.cost_micros.unwrap_or(0));
    }

    /// The first limit reached, checked before starting another step.
    pub fn check(&self, limits: &Limits, now: Millis) -> Option<BudgetHit> {
        let hit = |kind: BudgetKind, limit: u64, used: u64| BudgetHit { kind, limit, used };
        if let Some(l) = limits.steps.filter(|l| self.steps >= *l) {
            return Some(hit(BudgetKind::Steps, l, self.steps));
        }
        if let Some(l) = limits.tokens.filter(|l| self.tokens >= *l) {
            return Some(hit(BudgetKind::Tokens, l, self.tokens));
        }
        let wall = now.saturating_sub(self.started_at);
        if let Some(l) = limits.wall_ms.filter(|l| wall >= *l) {
            return Some(hit(BudgetKind::WallTime, l, wall));
        }
        if let Some(l) = limits.cost_micros.filter(|l| self.cost_micros >= *l) {
            return Some(hit(BudgetKind::Cost, l, self.cost_micros));
        }
        None
    }
}
