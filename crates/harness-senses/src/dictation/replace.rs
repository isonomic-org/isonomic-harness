// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person's replacements (rule 7.27): a trigger said becomes its
//! output, literally. While the text is cleaned up, and above all while a
//! model sees it, each output stands as a token `{{n}}`.

use super::{unspaced, Rules};

/// Text with each replacement output stood in for by a token.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Masked {
    /// The text; expansion `n` (from 1) is the token `{{n}}`.
    pub text: String,
    /// The outputs, in token order.
    pub outputs: Vec<String>,
}

fn boundary(c: Option<char>) -> bool {
    !c.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// The places of the person's terms in `lower`, as byte ranges.
fn term_spans(lower: &str, rules: &Rules<'_>) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    for t in rules.vocabulary.iter().map(|t| t.to_lowercase()) {
        let mut from = 0;
        while let Some(at) = lower[from..].find(&t).filter(|_| !t.is_empty()) {
            spans.push((from + at, from + at + t.len()));
            from += at + t.len();
        }
    }
    spans
}

/// Find triggers and mask their outputs (rule 7.27): any case, whole
/// words (a trigger in a script written without spaces needs no
/// boundary), the longest trigger at a place first, never inside one of
/// the person's terms. A trigger that is the whole text matches ignoring
/// marks and spaces.
pub fn mask(text: &str, rules: &Rules<'_>) -> Masked {
    let mut pairs: Vec<(String, &str)> = rules
        .replacements
        .iter()
        .filter(|(t, _)| !t.trim().is_empty())
        .map(|(t, o)| (t.to_lowercase(), o.as_str()))
        .collect();
    pairs.sort_by_key(|p| std::cmp::Reverse(p.0.chars().count()));
    let mut out = Masked::default();
    let bare = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    if let Some((_, o)) = pairs
        .iter()
        .find(|(t, _)| !bare(t).is_empty() && bare(t) == bare(text))
    {
        out.outputs.push((*o).to_owned());
        out.text = "{{1}}".to_owned();
        return out;
    }
    let lower = text.to_lowercase();
    // Lower case of a different length: no offsets to trust, no match.
    if lower.len() != text.len() {
        out.text = text.to_owned();
        return out;
    }
    let spans = term_spans(&lower, rules);
    let mut i = 0;
    while i < text.len() {
        let before = text[..i].chars().last();
        let found = pairs.iter().find(|(t, _)| {
            let end = i + t.len();
            let free = !spans.iter().any(|(s, e)| i < *e && end > *s);
            let spaceless = t.chars().any(unspaced);
            lower[i..].starts_with(t.as_str())
                && free
                && (spaceless || (boundary(before) && boundary(text[end..].chars().next())))
        });
        match found {
            Some((t, o)) => {
                out.outputs.push((*o).to_owned());
                out.text.push_str(&format!("{{{{{}}}}}", out.outputs.len()));
                i += t.len();
            }
            None => {
                let c = text[i..].chars().next().unwrap_or(' ');
                out.text.push(c);
                i += c.len_utf8();
            }
        }
    }
    out
}

/// Put the outputs back. `None` when a token is missing, repeated or new.
pub fn unmask(text: &str, outputs: &[String]) -> Option<String> {
    let mut seen = vec![false; outputs.len()];
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("{{") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let closed = digits > 0 && after[digits..].starts_with("}}");
        if !closed {
            out.push_str("{{");
            rest = after;
            continue;
        }
        let n: usize = after[..digits].parse().ok()?;
        let slot = seen.get_mut(n.checked_sub(1)?)?;
        if *slot {
            return None;
        }
        *slot = true;
        out.push_str(&outputs[n - 1]);
        rest = &after[digits + 2..];
    }
    out.push_str(rest);
    seen.iter().all(|s| *s).then_some(out)
}

/// `unmask(mask(text))`: the substitutions applied directly.
pub fn replace(text: &str, rules: &Rules<'_>) -> String {
    let m = mask(text, rules);
    unmask(&m.text, &m.outputs).unwrap_or(m.text)
}

#[cfg(test)]
#[path = "replace_tests.rs"]
mod tests;
