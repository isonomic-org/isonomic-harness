// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `agents` kit: one tool that hands a task to a helper
//! (`docs/agents.md`), and the codes of this package.

use super::{field, KitSpec};
use crate::kinds::{Concurrency, Effect, ScopeKind};

/// The persona of a helper session, five sentences.
pub const DELEGATE_PERSONA: &str = "You are a helper working on one task for another assistant. \
Use the tools you have. Finish with a short report: what you found, with exact names, paths and \
addresses, and what you could not do. Only your last reply reaches the other assistant. \
Do not ask questions.";

/// The most characters of a task, after trimming.
pub const TASK_MAX_CHARS: usize = 8000;
/// The most characters of a helper's title.
pub const TITLE_MAX_CHARS: usize = 60;

/// The tools of the `agents` kit.
pub const AGENTS_SPECS: &[KitSpec] = &[KitSpec {
    kit: "agents",
    name: "delegate_task",
    description: "Hand one self-contained reading task to a helper that cannot change anything. \
You get its report. It sees only what you write in task.",
    fields: &[
        field(
            "task",
            "string",
            "What to find out, with every fact needed",
            true,
        ),
        field(
            "title",
            "string",
            "Three to six words for the person",
            false,
        ),
    ],
    effects: &[Effect::ReadsPrivateData, Effect::IngestsUntrustedContent],
    concurrency: Concurrency::Parallel,
    scope: ScopeKind::Session,
    core: true,
    since_revision: 10,
}];

/// Error codes of this package (`docs/agents.md`).
pub mod errors {
    /// Delegation is off for this session (depth limit 0, or no helper slot on this profile).
    pub const OFF: &str = "delegate.off";
    /// A helper may not start a helper here.
    pub const TOO_DEEP: &str = "delegate.too_deep";
    /// As many helpers as allowed are running now.
    pub const TOO_MANY: &str = "delegate.too_many";
    /// This turn has used all its helpers.
    pub const LIMIT: &str = "delegate.limit";
    /// The helper ended without finishing: a limit, a model failure, a restart.
    pub const FAILED: &str = "delegate.failed";
    /// The person stopped the helper.
    pub const STOPPED: &str = "delegate.stopped";
    /// A helper's call would have asked the person; it was denied instead.
    pub const NEEDS_PERSON: &str = "delegate.needs_person";
    /// Two questions were skipped in this turn; no third is shown.
    pub const ASK_DISMISSED: &str = "ask.dismissed";
    /// Plan mode is on and the call would change something.
    pub const PLAN_READ_ONLY: &str = "plan.read_only";
    /// Plan mode is on and nobody can review the plan in this session.
    pub const PLAN_NO_REVIEWER: &str = "plan.no_reviewer";

    /// Every code above, in order.
    pub const ALL: &[&str] = &[
        OFF,
        TOO_DEEP,
        TOO_MANY,
        LIMIT,
        FAILED,
        STOPPED,
        NEEDS_PERSON,
        ASK_DISMISSED,
        PLAN_READ_ONLY,
        PLAN_NO_REVIEWER,
    ];
}
