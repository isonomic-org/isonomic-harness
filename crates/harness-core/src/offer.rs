// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a session is offered: one capability table for a hardware profile
//! and a model, and the rule that admits kit tools (`docs/kits.md`).
//! [`display_capable`](crate::display::display_capable) is a thin wrapper
//! over the table.

use crate::access::{grant_effect, HeldGrant};
use crate::display::SMALLEST_MODEL;
use crate::kinds::Profile;
use crate::payload::ToolSpec;

pub mod bytes;
pub mod left_out;

/// The tool kits a preset may name in `[kits] use`, in no order.
pub const KITS: &[&str] = &[
    "files",
    "shell",
    "web",
    "browser",
    "computer",
    "documents",
    "media",
    "speech",
    "meetings",
    "memory",
    "agents",
    "connectors",
];

/// The most display tools an interactive preset offers.
pub const MAX_DISPLAY_TOOLS: usize = 5;

/// What the capability table allows a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    /// How many display tools; 0 offers none.
    pub display_tools: usize,
    /// How many kit tools, core tools first; 0 offers none.
    pub kit_tools: usize,
    /// The largest result per kit call, in bytes; `None` when no kit tool is
    /// offered.
    pub result_cap: Option<usize>,
    /// How many skills the catalog lists; 0 offers no skills at all
    /// (`docs/skills.md`).
    pub skill_entries: usize,
    /// The largest skill catalog, in bytes.
    pub skill_bytes: usize,
    /// Estimated tokens of the person's own typed text that stay word
    /// for word after a summary: 600 on intel, 2,000 on standard and
    /// low, 4,000 on high and when no profile is known. Set by profile
    /// alone, whatever else is offered.
    pub keep_user_tokens: u64,
    /// Bytes the offered specs may take together, in the count of
    /// [`bytes::spec_bytes`]: 2,048 intel, 6,144 standard, 12,288 high. 0
    /// when no kit tool is offered: then no byte rule applies.
    pub spec_bytes: usize,
    /// Bytes the results of one step may take together: three times
    /// `result_cap`. `None` with no result cap.
    pub step_result_bytes: Option<usize>,
    /// Calls of one parallel batch that run at once: 2 intel, 4 standard,
    /// 8 high, 1 otherwise.
    pub batch_width: usize,
    /// Helpers that may run at once in one session tree: 1 intel, 2
    /// standard and high, 0 otherwise.
    pub helpers: usize,
    /// A helper's wall-time limit when the preset names none, in
    /// milliseconds: 1,800,000 intel, 600,000 standard and high.
    pub helper_wall_ms: u64,
    /// The most characters of the open-items block and the stale notice:
    /// 400 intel, 1,000 standard and high, 0 (neither is written)
    /// otherwise.
    pub open_items_chars: usize,
    /// Whether a capture may ask for live partial text: false intel, true
    /// standard and high, false otherwise.
    pub partials: bool,
}

/// Effective settings for trimming old tool results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrimRule {
    /// A result longer than this many bytes is a candidate.
    pub over_bytes: u64,
    /// Bytes kept from the start.
    pub head_bytes: u64,
    /// Bytes kept from the end.
    pub tail_bytes: u64,
}

impl Offer {
    /// Nothing, with the typed text kept when no profile is known.
    pub const NONE: Offer = Offer {
        display_tools: 0,
        kit_tools: 0,
        result_cap: None,
        skill_entries: 0,
        skill_bytes: 0,
        keep_user_tokens: 4_000,
        spec_bytes: 0,
        step_result_bytes: None,
        batch_width: 1,
        helpers: 0,
        helper_wall_ms: 0,
        open_items_chars: 0,
        partials: false,
    };

    /// The trim rule for this offer and a preset's three numbers.
    ///
    /// With no result cap, or a cap of at least twice `over`, the
    /// preset's numbers stand. Otherwise `over_bytes = cap / 2`,
    /// `head_bytes = cap / 4`, `tail_bytes = cap / 8`, so a result the
    /// cap let through can still be trimmed.
    pub fn trim(&self, over: u64, head: u64, tail: u64) -> TrimRule {
        match self.result_cap.map(|c| c as u64) {
            Some(cap) if cap / 2 < over => TrimRule {
                over_bytes: cap / 2,
                head_bytes: cap / 4,
                tail_bytes: cap / 8,
            },
            _ => TrimRule {
                over_bytes: over,
                head_bytes: head,
                tail_bytes: tail,
            },
        }
    }
}

/// Tokens of typed text kept after a summary on `profile`.
fn keep_user_tokens(profile: Option<&Profile>) -> u64 {
    match profile {
        Some(Profile::Intel) => 600,
        Some(Profile::Standard | Profile::Low) => 2_000,
        _ => 4_000,
    }
}

/// The capability table. Low, unknown or no profile, the smallest local
/// model, and a model that cannot call tools get nothing. Otherwise:
/// intel 4 kit tools and 2 KiB, standard 12 and 8 KiB, high 20 and 16 KiB,
/// each with the display spec's display tools; and a skill catalog of 8
/// entries in 600 bytes, 24 in 2 KiB, 48 in 4 KiB. Starting values, to be
/// measured on the Intel machine. The typed text kept after a summary
/// follows the profile alone ([`Offer::keep_user_tokens`]).
pub fn offer(profile: Option<&Profile>, model: &str, calls_tools: bool) -> Offer {
    let keep_user_tokens = keep_user_tokens(profile);
    let none = Offer {
        keep_user_tokens,
        ..Offer::NONE
    };
    if model == SMALLEST_MODEL || !calls_tools {
        return none;
    }
    let (kit_tools, cap, skill_entries, skill_bytes, spec_bytes, batch_width) = match profile {
        Some(Profile::Intel) => (4, 2 * 1024, 8, 600, 2_048, 2),
        Some(Profile::Standard) => (12, 8 * 1024, 24, 2 * 1024, 6_144, 4),
        Some(Profile::High) => (20, 16 * 1024, 48, 4 * 1024, 12_288, 8),
        _ => return none,
    };
    let (helpers, helper_wall_ms, open_items_chars) = match profile {
        Some(Profile::Intel) => (1, 1_800_000, 400),
        _ => (2, 600_000, crate::lists::OPEN_ITEMS_MAX_CHARS),
    };
    Offer {
        display_tools: MAX_DISPLAY_TOOLS,
        kit_tools,
        result_cap: Some(cap),
        skill_entries,
        skill_bytes,
        keep_user_tokens,
        spec_bytes,
        step_result_bytes: Some(3 * cap),
        batch_width,
        helpers,
        helper_wall_ms,
        open_items_chars,
        partials: !matches!(profile, Some(Profile::Intel)),
    }
}

/// Which kit a tool belongs to, from its spec in harness-core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KitMember {
    /// One of [`KITS`].
    pub kit: &'static str,
    /// A core tool, admitted before the kit's others.
    pub core: bool,
}

/// One kit tool as the offer rule sees it.
#[derive(Clone, Copy, Debug)]
pub struct KitCandidate<'a> {
    /// Its spec; `scope` must be set.
    pub spec: &'a ToolSpec,
    /// Its kit, one of [`KITS`].
    pub kit: &'a str,
    /// Admitted before the kit's other tools.
    pub core: bool,
}

/// The kit tools a session is offered, by name, in admission order. A tool
/// passes when its kit is in `kits` (the preset's order) and a held grant
/// could cover its act on its scope kind; a tool with no scope, or a scope
/// kind no grant is held for by design, passes too. Core tools are admitted
/// first, kit by kit in the preset's order, then the rest in the same order,
/// up to `budget`.
pub fn admit(
    kits: &[String],
    candidates: &[KitCandidate<'_>],
    held: &[HeldGrant],
    budget: usize,
) -> Vec<String> {
    admit_split(kits, candidates, held, budget).offered
}

/// What [`admit_split`] decided: the tools offered and the ones that passed
/// every filter but not the count, both in admission order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Admitted {
    /// Offered, at most the budget.
    pub offered: Vec<String>,
    /// Passed the filters, left out by the count: findable.
    pub left_out: Vec<String>,
}

/// [`admit`], keeping the tools the count left out. A tool that failed a
/// filter is in neither list.
pub fn admit_split(
    kits: &[String],
    candidates: &[KitCandidate<'_>],
    held: &[HeldGrant],
    budget: usize,
) -> Admitted {
    let usable = |c: &KitCandidate<'_>| match grant_effect(c.spec.scope.as_ref(), &c.spec.effects) {
        None => true,
        Some(e) => held
            .iter()
            .any(|h| h.effect == e && Some(&h.scope.kind) == c.spec.scope.as_ref()),
    };
    let mut passed: Vec<String> = Vec::new();
    for core in [true, false] {
        for kit in kits {
            for c in candidates {
                let new = !passed.contains(&c.spec.name);
                if new && c.core == core && c.kit == kit && usable(c) {
                    passed.push(c.spec.name.clone());
                }
            }
        }
    }
    let left_out = passed.split_off(budget.min(passed.len()));
    Admitted {
        offered: passed,
        left_out,
    }
}

#[cfg(test)]
#[path = "offer_tests.rs"]
mod tests;
