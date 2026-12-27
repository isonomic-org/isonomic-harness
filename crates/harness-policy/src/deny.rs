// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Deny rules: a tool forbidden on what matches a pattern. A hit is never
//! asked, never remembered, and wins over every grant, session answer and
//! autonomy level.

use harness_core::access::{DenyRule, Subjects};
use harness_core::policy_codes::{POLICY_DENIED, POLICY_UNREADABLE};
use harness_core::shell::COMMAND_TOOLS;

pub use harness_core::access::deny_limits::{validate, PATTERN_MAX, RULES_MAX};

/// Why a call is refused by a rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DenyHit {
    /// This pattern matched.
    Rule(String),
    /// A rule exists for the tool and its input could not be read.
    Unreadable,
}

impl DenyHit {
    /// `policy.denied` or `policy.unreadable`.
    pub fn code(&self) -> &'static str {
        match self {
            DenyHit::Rule(_) => POLICY_DENIED,
            DenyHit::Unreadable => POLICY_UNREADABLE,
        }
    }

    /// The sentence the model reads.
    pub fn text(&self) -> String {
        match self {
            DenyHit::Rule(p) => format!("A rule forbids this: {p}"),
            DenyHit::Unreadable => "A rule limits this tool and the command could not be read completely, so it was not run.".into(),
        }
    }
}

/// Whether `text` matches `pattern`, ignoring case: `*` matches any run of
/// characters, `?` exactly one, and the match is over the whole text. At
/// most `pattern.len() * text.len()` steps (one saved star).
pub fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut i, mut j) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while j < t.len() {
        if i < p.len() && (p[i] == '?' || p[i] == t[j]) && p[i] != '*' {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some((i, j));
            i += 1;
        } else if let Some((si, sj)) = star {
            i = si + 1;
            j = sj + 1;
            star = Some((si, sj + 1));
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// Whether a rule is about `tool`: its own name, `*`, or another tool whose
/// subjects are commands ([`COMMAND_TOOLS`]).
fn names(rule: &DenyRule, tool: &str) -> bool {
    let commands = |t: &str| COMMAND_TOOLS.contains(&t);
    rule.tool == "*" || rule.tool == tool || (commands(&rule.tool) && commands(tool))
}

/// The first rule, in list order, that forbids `tool` on `subjects`.
pub fn check(rules: &[DenyRule], tool: &str, subjects: &Subjects) -> Option<DenyHit> {
    rules
        .iter()
        .filter(|r| names(r, tool))
        .find_map(|r| match subjects {
            Subjects::Unreadable => Some(DenyHit::Unreadable),
            Subjects::Listed(list) => (r.pattern == "*"
                || list.iter().any(|s| glob(&r.pattern, s)))
            .then(|| DenyHit::Rule(r.pattern.clone())),
        })
}

/// Whether a rule forbids every use of `tool` (pattern `*`).
pub fn blocked(rules: &[DenyRule], tool: &str) -> bool {
    rules.iter().any(|r| names(r, tool) && r.pattern == "*")
}
