// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Spec bytes: what a spec costs the model, the limits on one spec, the
//! byte admission of a session's tools, and the share of one step's
//! result budget a result may take (`docs/tools.md`).

use crate::payload::ToolSpec;

/// The most one engine spec may take.
pub const SPEC_MAX: usize = 400;
/// The most one client spec may take.
pub const CLIENT_SPEC_MAX: usize = 800;
/// The smallest a result is cut to by the step budget.
pub const RESULT_FLOOR: usize = 256;

/// The size of a spec as the model pays for it: bytes of the name, plus
/// bytes of the description, plus bytes of the input schema as compact
/// JSON.
pub fn spec_bytes(spec: &ToolSpec) -> usize {
    let schema = spec.input_schema.to_json().len();
    spec.name.len() + spec.description.len() + schema
}

/// `Err(bytes)` when the spec is over `max`.
pub fn check_spec(spec: &ToolSpec, max: usize) -> Result<(), usize> {
    match spec_bytes(spec) {
        n if n > max => Err(n),
        _ => Ok(()),
    }
}

/// Where a tool stands in the byte admission order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ByteClass {
    /// `result_read`.
    ResultRead,
    /// A kit's core tool.
    KitCore,
    /// An engine tool of the preset's allow-list, in preset order.
    Allowed,
    /// Any other kit tool.
    Kit,
    /// A skill tool.
    Skill,
    /// A client tool, in name order.
    Client,
}

/// A tool that passed every filter and the kit count.
#[derive(Clone, Copy, Debug)]
pub struct ByteCandidate<'a> {
    /// Its spec.
    pub spec: &'a ToolSpec,
    /// Its place in the order.
    pub class: ByteClass,
}

/// The result of byte admission.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fit {
    /// Names offered, in admission order.
    pub offered: Vec<String>,
    /// Names left out, in admission order.
    pub left_out: Vec<String>,
    /// `find_tool` is offered (something was left out).
    pub find_tool: bool,
}

/// Byte admission. Candidates are taken in class order (stably); each is
/// offered when the bytes so far plus its own are within `budget`, else
/// left out, and later, smaller ones may still fit. When anything was
/// left out the pass runs again with `find_tool_bytes` held back, and
/// `find_tool` is offered. A budget of 0 is no byte rule: all are offered.
pub fn fit(candidates: &[ByteCandidate<'_>], budget: usize, find_tool_bytes: usize) -> Fit {
    let mut sorted: Vec<&ByteCandidate<'_>> = candidates.iter().collect();
    sorted.sort_by_key(|c| c.class);
    let pass = |budget: usize| {
        let (mut offered, mut left_out, mut used) = (Vec::new(), Vec::new(), 0);
        for c in &sorted {
            let bytes = spec_bytes(c.spec);
            if used + bytes <= budget {
                used += bytes;
                offered.push(c.spec.name.clone());
            } else {
                left_out.push(c.spec.name.clone());
            }
        }
        (offered, left_out)
    };
    if budget == 0 {
        let offered = sorted.iter().map(|c| c.spec.name.clone()).collect();
        return Fit {
            offered,
            ..Fit::default()
        };
    }
    let (offered, left_out) = pass(budget);
    if left_out.is_empty() {
        return Fit {
            offered,
            left_out,
            find_tool: false,
        };
    }
    let (offered, left_out) = pass(budget.saturating_sub(find_tool_bytes));
    Fit {
        offered,
        left_out,
        find_tool: true,
    }
}

/// Bytes a result may take: `min(cap, max(RESULT_FLOOR, budget - used))`,
/// with `budget - used` floored at 0.
pub fn allowance(cap: usize, budget: usize, used: usize) -> usize {
    cap.min(RESULT_FLOOR.max(budget.saturating_sub(used)))
}
