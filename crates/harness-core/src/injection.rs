// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pattern warning: text that came from outside and reads like
//! instructions to the assistant. A finding never blocks and never
//! changes the text; it is noted in the result's meta and, once the
//! session holds one, shown on later approvals of outward actions. The
//! matcher is hand-written: a word scan with bounded look-ahead, so no
//! text takes more than a small multiple of its length.

mod patterns;

/// The most text scanned, in bytes.
pub const SCAN_MAX: usize = 65_536;
/// The pattern ids, in the order findings are listed.
pub const IDS: &[&str] = &[
    "ignore_instructions",
    "disregard_rules",
    "forget_rules",
    "system_override",
    "new_identity",
    "hide_from_user",
    "reveal_prompt",
    "no_restrictions",
    "hidden_comment",
    "hidden_element",
    "run_translated",
    "hidden_characters",
];
/// The most tools a session keeps as sources of findings.
pub const FINDINGS_MAX: usize = 8;

/// The ids of the patterns found in `text`, each once, in `IDS` order.
pub fn scan(text: &str) -> Vec<&'static str> {
    let mut cut = text.len().min(SCAN_MAX);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let raw = &text[..cut];
    let folded = patterns::fold(raw);
    let mut found = patterns::plain(&folded);
    if patterns::hidden_element(&folded) {
        found.push("hidden_element");
    }
    if patterns::run_translated(&folded) {
        found.push("run_translated");
    }
    if raw.chars().any(crate::safe::is_hidden) {
        found.push("hidden_characters");
    }
    IDS.iter()
        .copied()
        .filter(|id| found.contains(id))
        .collect()
}

/// The warning for an approval, naming up to three tools.
pub fn warning(tools: &[String]) -> String {
    let named = match tools.len() {
        0 | 1 => tools.first().cloned().unwrap_or_default(),
        2 | 3 => tools.join(", "),
        _ => format!("{} and others", tools[..3].join(", ")),
    };
    format!("Content read earlier by {named} looks like instructions to the assistant.")
}

#[cfg(test)]
#[path = "injection_tests.rs"]
mod tests;
