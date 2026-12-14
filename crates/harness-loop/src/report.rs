// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Live reports of a step: how much of its request's leading part the
//! previous request already held. Never stored, never replayed.

use harness_core::{StepId, Usage};
use harness_log::view::PrefixReport;

/// What the loop reports beside a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// Emitted right before the `Output::Request` of a reply or summary
    /// step (again before a retry's), and once more when its reply is
    /// done.
    Step(StepReport),
}

/// Prefix reuse of one step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepReport {
    /// The step.
    pub step: StepId,
    /// The comparison with the previous reply or summary request. `None`
    /// on the first request after a load.
    pub prefix: Option<PrefixReport>,
    /// Input tokens the model server reported. `None` until the reply is
    /// done, and when it reported no usage.
    pub input_tokens: Option<u64>,
    /// The part of the input the model server reused.
    pub cached_tokens: Option<u64>,
}

impl StepReport {
    /// The report of a step whose reply is done with `usage`: both counts
    /// are absent when the usage is all zero.
    pub fn done(step: StepId, prefix: Option<PrefixReport>, usage: &Usage) -> Self {
        let none = *usage == Usage::default();
        StepReport {
            step,
            prefix,
            input_tokens: (!none).then_some(usage.input_tokens),
            cached_tokens: (!none).then_some(usage.cached_tokens),
        }
    }
}
