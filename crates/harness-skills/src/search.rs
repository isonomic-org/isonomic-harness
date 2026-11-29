// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `skill_search`'s matching: plain words against a skill's name, summary
//! and description. No reference specifies it; it is small on purpose.

use crate::catalog::Skill;

/// The words of a text: lowercase runs of letters and digits, once each.
fn words(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in text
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

/// Whether a query word matches a word of a skill: the same word, or one
/// the start of the other when the shorter has three characters or more
/// (so `test` finds `tests`).
fn matches(query: &str, word: &str) -> bool {
    let (short, long) = match query.len() <= word.len() {
        true => (query, word),
        false => (word, query),
    };
    query == word || (short.chars().count() >= 3 && long.starts_with(short))
}

/// Up to `limit` skills that match `query`, best first; equal matches
/// keep the offer order. A query word found in the name counts 3, in the
/// summary 2, in the description 1. A skill scoring under half of the best
/// is left out, so a common word alone does not fill the list.
pub fn search<'a>(skills: &'a [Skill], query: &str, limit: usize) -> Vec<&'a Skill> {
    let query = words(query);
    let hit = |text: &str, q: &str| words(text).iter().any(|w| matches(q, w));
    let mut scored: Vec<(usize, &Skill)> = skills
        .iter()
        .map(|s| {
            let score = query.iter().map(|q| {
                if hit(&s.name, q) {
                    3
                } else if hit(&s.summary, q) {
                    2
                } else {
                    usize::from(hit(&s.description, q))
                }
            });
            (score.sum(), s)
        })
        .filter(|(score, _)| *score > 0)
        .collect();
    scored.sort_by_key(|s| std::cmp::Reverse(s.0));
    let best = scored.first().map_or(0, |s| s.0);
    scored.retain(|(score, _)| score * 2 >= best);
    scored.into_iter().take(limit).map(|(_, s)| s).collect()
}
