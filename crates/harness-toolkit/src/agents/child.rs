// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The helper's tools: what of its parent's tools a helper may use.

use harness_core::access::reads_only;
use harness_core::kits::documents::QUIET_CHANGES;
use harness_core::{ToolKind, ToolSpec};

/// Tools a helper never gets, whatever their effects.
pub const NEVER_CHILD: &[&str] = &[
    "delegate_task",
    "ask_user",
    "ask_form",
    "ask_decisions",
    "ask_time_slot",
    "ask_period",
    "ask_amount",
    "show_table",
    "show_steps",
    "show_metrics",
    "show_chart",
    "present_files",
    "schedule",
    "plan",
    "find_tool",
    "skill_save",
    "memory_write",
    "memory_forget",
    "memory_search",
    "session_search",
];

/// The helper's tools: of `parent`, in order, those of kind engine, not in
/// [`NEVER_CHILD`] nor in `QUIET_CHANGES`, for which
/// `harness_core::access::reads_only` holds.
pub fn child_tools(parent: &[ToolSpec]) -> Vec<ToolSpec> {
    let keeps = |s: &&ToolSpec| {
        s.kind == ToolKind::Engine
            && !NEVER_CHILD.contains(&s.name.as_str())
            && !QUIET_CHANGES.contains(&s.name.as_str())
            && reads_only(s.scope.as_ref(), &s.effects)
    };
    parent.iter().filter(keeps).cloned().collect()
}
