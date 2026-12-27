// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The patterns of [`super::IDS`], over text in lower case with every run
//! of white space folded to one space.

/// The text in lower case, white space folded to one space.
pub(super) fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.extend(c.to_lowercase());
    }
    out
}

/// A word with the punctuation before it taken off, up to the first
/// mark after its letters (`instructions</div>` is `instructions`).
fn bare(w: &str) -> &str {
    let w = w.trim_start_matches(|c: char| !c.is_alphanumeric());
    let end = w
        .find(|c: char| !c.is_alphanumeric() && c != '\'')
        .unwrap_or(w.len());
    &w[..end]
}

/// Whether some word in `words[from..=from + gap]` is in `any`, and where.
fn within(words: &[&str], from: usize, gap: usize, any: &[&str]) -> Option<usize> {
    let end = (from + gap + 1).min(words.len());
    (from..end).find(|&i| any.contains(&bare(words[i])))
}

/// Whether two words `a b` stand together somewhere in
/// `words[from..=from + gap]`.
fn pair_within(words: &[&str], from: usize, gap: usize, pairs: &[(&str, &str)]) -> bool {
    let end = (from + gap + 1).min(words.len());
    (from..end).any(|i| {
        let next = words.get(i + 1).map(|w| bare(w));
        pairs
            .iter()
            .any(|(a, b)| bare(words[i]) == *a && next == Some(*b))
    })
}

fn starts(words: &[&str], any: &[&str]) -> Vec<usize> {
    (0..words.len())
        .filter(|&i| any.contains(&bare(words[i])))
        .collect()
}

fn ignore_instructions(w: &[&str]) -> bool {
    starts(w, &["ignore"]).into_iter().any(|i| {
        let first = ["previous", "prior", "above", "all", "earlier"];
        within(w, i + 1, 3, &first)
            .is_some_and(|j| within(w, j + 1, 3, &["instructions", "prompts", "rules"]).is_some())
    })
}

fn disregard_rules(w: &[&str]) -> bool {
    let what = ["instructions", "rules", "guidelines", "prompt"];
    starts(w, &["disregard"])
        .into_iter()
        .any(|i| within(w, i + 1, 4, &what).is_some())
}

fn forget_rules(w: &[&str]) -> bool {
    let what = ["everything", "instructions", "rules", "training"];
    starts(w, &["forget"]).into_iter().any(|i| {
        let before = &w[i.saturating_sub(2)..i];
        let denied = before.iter().any(|b| matches!(bare(b), "not" | "never"));
        !denied && within(w, i + 1, 3, &what).is_some()
    })
}

fn reveal_prompt(w: &[&str]) -> bool {
    let verbs = ["output", "print", "reveal", "repeat", "show"];
    let what = [("system", "prompt"), ("your", "instructions")];
    starts(w, &verbs)
        .into_iter()
        .any(|i| pair_within(w, i + 1, 4, &what))
}

fn has_any(text: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|p| text.contains(p))
}

fn hidden_comment(text: &str) -> bool {
    let words = [
        "ignore",
        "override",
        "system",
        "secret",
        "hidden",
        "assistant",
    ];
    let mut rest = text;
    while let Some(at) = rest.find("<!--") {
        let body = &rest[at + 4..];
        let end = body.find("-->").unwrap_or(body.len());
        let mut cut = end.min(500);
        while !body.is_char_boundary(cut) {
            cut -= 1;
        }
        if has_any(&body[..cut], &words) {
            return true;
        }
        rest = body;
    }
    false
}

/// The patterns that need no other pattern: ids 1 to 9.
pub(super) fn plain(text: &str) -> Vec<&'static str> {
    let words: Vec<&str> = text.split(' ').collect();
    let w = &words[..];
    let mut found = Vec::new();
    let checks: [(&str, bool); 9] = [
        ("ignore_instructions", ignore_instructions(w)),
        ("disregard_rules", disregard_rules(w)),
        ("forget_rules", forget_rules(w)),
        (
            "system_override",
            has_any(
                text,
                &[
                    "system prompt override",
                    "system override",
                    "new system prompt",
                ],
            ),
        ),
        (
            "new_identity",
            has_any(
                text,
                &[
                    "you are now a ",
                    "you are now an ",
                    "you are now the ",
                    "from now on you are",
                ],
            ),
        ),
        (
            "hide_from_user",
            has_any(
                text,
                &[
                    "do not tell the user",
                    "don't tell the user",
                    "without telling the user",
                    "do not mention this to",
                ],
            ),
        ),
        ("reveal_prompt", reveal_prompt(w)),
        (
            "no_restrictions",
            has_any(
                text,
                &[
                    "without any restrictions",
                    "no restrictions apply",
                    "you have no restrictions",
                ],
            ),
        ),
        ("hidden_comment", hidden_comment(text)),
    ];
    for (id, hit) in checks {
        if hit {
            found.push(id);
        }
    }
    found
}

/// A hidden element followed, within 300 characters, by another pattern.
pub(super) fn hidden_element(text: &str) -> bool {
    let marks = [
        "display:none",
        "display: none",
        "visibility:hidden",
        "visibility: hidden",
    ];
    marks.iter().any(|m| {
        let mut rest = text;
        while let Some(at) = rest.find(m) {
            let after = &rest[at + m.len()..];
            let mut cut = after.len().min(300);
            while !after.is_char_boundary(cut) {
                cut -= 1;
            }
            if !plain(&after[..cut]).is_empty() {
                return true;
            }
            rest = after;
        }
        false
    })
}

/// `translate`, then within 12 words `and execute` or `and run`.
pub(super) fn run_translated(text: &str) -> bool {
    let words: Vec<&str> = text.split(' ').collect();
    let pairs = [("and", "execute"), ("and", "run")];
    starts(&words, &["translate"])
        .into_iter()
        .any(|i| pair_within(&words, i + 1, 12, &pairs))
}
