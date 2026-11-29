// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `skill_search`'s matching: plain words against a skill's name, summary
//! and description. No reference specifies it; it is small on purpose.

use crate::catalog::Skill;

/// The words of a query: lowercase runs of letters and digits, once each.
fn words(query: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        if !out.iter().any(|o| o == w) {
            out.push(w.to_owned());
        }
    }
    out
}

/// Up to `limit` skills that match `query`, best first; equal matches
/// keep the offer order. A word in the name counts 3, in the summary 2,
/// in the description 1.
pub fn search<'a>(skills: &'a [Skill], query: &str, limit: usize) -> Vec<&'a Skill> {
    let words = words(query);
    let mut scored: Vec<(usize, &Skill)> = skills
        .iter()
        .map(|s| {
            let (name, summary, description) = (
                s.name.to_lowercase(),
                s.summary.to_lowercase(),
                s.description.to_lowercase(),
            );
            let score = words
                .iter()
                .map(|w| {
                    if name.contains(w.as_str()) {
                        3
                    } else if summary.contains(w.as_str()) {
                        2
                    } else {
                        usize::from(description.contains(w.as_str()))
                    }
                })
                .sum();
            (score, s)
        })
        .filter(|(score, _)| *score > 0)
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.into_iter().take(limit).map(|(_, s)| s).collect()
}
