// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `[display]` and `[ask]` keys of the widget tier: `found`, which names
//! widgets of the tier only (while `tools` names core widgets only), and
//! `max_per_turn`, which may only tighten the harness's limits.

use super::Check;
use harness_core::components::{ASKS_PER_TURN, SHOWS_PER_TURN};
use harness_core::display::Tier;
use harness_core::{ask, display};

/// The tier of the widget named `name` in `[kind]`, if it is one.
fn tier(kind: &str, name: &str) -> Option<Tier> {
    match kind {
        "display" => display::display_spec(name).map(|s| s.tier),
        _ => ask::ask_spec(name).map(|s| s.tier),
    }
}

fn noun(kind: &str) -> &'static str {
    match kind {
        "display" => "display widget",
        _ => "ask widget",
    }
}

/// `[kind] tools` names no widget of the tier.
pub(super) fn core_only(c: &mut Check, kind: &str, tools: &[String]) {
    for (i, t) in tools.iter().enumerate() {
        if tier(kind, t) == Some(Tier::Found) {
            c.error(
                &format!("{kind}.tools[{i}]"),
                format!("\"{t}\" is in the widget tier: list it in {kind}.found"),
            );
        }
    }
}

/// `[kind] found`, checked: known widgets of the tier, each once.
pub(super) fn found(c: &mut Check, kind: &str, names: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, t) in names.iter().enumerate() {
        let path = format!("{kind}.found[{i}]");
        match tier(kind, t) {
            None => c.error(&path, format!("\"{t}\" is not a {}", noun(kind))),
            Some(Tier::Core) => c.error(
                &path,
                format!("\"{t}\" is not in the widget tier: list it in {kind}.tools"),
            ),
            Some(_) if out.contains(t) => c.warn(&path, format!("\"{t}\" is listed twice")),
            Some(_) => out.push(t.clone()),
        }
    }
    out
}

/// `[kind] max_per_turn`, checked: 1 to the harness's own limit.
pub(super) fn per_turn(c: &mut Check, kind: &str, n: Option<u32>) -> Option<usize> {
    let most = match kind {
        "display" => SHOWS_PER_TURN,
        _ => ASKS_PER_TURN,
    };
    let n = n? as usize;
    if (1..=most).contains(&n) {
        return Some(n);
    }
    c.error(
        &format!("{kind}.max_per_turn"),
        format!("is {n}; it may be 1 to {most}"),
    );
    None
}
