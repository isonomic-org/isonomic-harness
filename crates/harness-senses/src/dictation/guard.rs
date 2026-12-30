// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A model's clean-up, kept on a short leash (rule 7.25): the request
//! frames the dictated text, the reply is cleaned, and a reply that is
//! not a rewrite of the same words is refused.

mod words;

use super::unspaced;
use harness_core::capture::PolishFail;

/// The delimiter lines around dictated text in a clean-up request.
pub const OPEN: &str = "<dictation>";
/// See [`OPEN`].
pub const CLOSE: &str = "</dictation>";

/// The user message of a clean-up turn (rule 7.25.3): the app and field
/// when known, then the masked text between the delimiter lines.
pub fn request_text(app: Option<&str>, field: Option<&str>, masked: &str) -> String {
    let mut head = Vec::new();
    if let Some(app) = app {
        head.push(format!("App: {app}."));
    }
    if let Some(field) = field {
        head.push(format!("Field: {field}."));
    }
    let mut out = String::new();
    if !head.is_empty() {
        out.push_str(&head.join(" "));
        out.push('\n');
    }
    out.push_str(&format!("{OPEN}\n{masked}\n{CLOSE}"));
    out
}

/// Strip a leading think block and zero-width characters; trim (7.25.6).
pub fn clean_reply(reply: &str) -> String {
    let trimmed = reply.trim_start();
    let body = match trimmed.strip_prefix("<think>") {
        Some(rest) => rest.split_once("</think>").map_or("", |(_, after)| after),
        None => trimmed,
    };
    let kept: String = body
        .chars()
        .filter(|c| !matches!(c, '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}'))
        .collect();
    kept.trim().to_owned()
}

/// The digit runs of `text`.
fn numbers(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|r| !r.is_empty())
        .collect()
}

/// The distinct content words of `text`: lower-case alphabetic words that
/// are not stop words.
fn content(text: &str) -> std::collections::BTreeSet<String> {
    text.split(|c: char| !c.is_alphabetic())
        .map(str::to_lowercase)
        .filter(|w| !w.is_empty() && !words::is_stop(w))
        .collect()
}

/// Accept or refuse a model's rewrite of `input` (rule 7.25.7). `tokens`:
/// how many mask tokens `input` holds. The first failure answers.
pub fn guard(
    input: &str,
    reply: &str,
    vocabulary: &[String],
    tokens: usize,
) -> Result<(), PolishFail> {
    if !reply.chars().any(char::is_alphanumeric) {
        return Err(PolishFail::Blank);
    }
    if reply.lines().any(|l| l.trim() == OPEN || l.trim() == CLOSE) {
        return Err(PolishFail::Delimiter);
    }
    let (got, had) = (reply.chars().count() * 2, input.chars().count() * 2);
    if got < had / 2 || got > had * 3 / 2 {
        return Err(PolishFail::Length);
    }
    let theirs = numbers(reply);
    if numbers(input).iter().any(|n| !theirs.contains(n)) {
        return Err(PolishFail::Number);
    }
    let (input_lower, reply_lower) = (input.to_lowercase(), reply.to_lowercase());
    let lost_term = vocabulary
        .iter()
        .map(|t| t.to_lowercase())
        .any(|t| !t.is_empty() && input_lower.contains(&t) && !reply_lower.contains(&t));
    let once = |n: usize| reply.matches(&format!("{{{{{n}}}}}")).count() == 1;
    let stray = reply.match_indices("{{").any(|(at, _)| {
        let after = &reply[at + 2..];
        let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        digits > 0
            && after[digits..].starts_with("}}")
            && after[..digits]
                .parse::<usize>()
                .is_ok_and(|n| n == 0 || n > tokens)
    });
    if lost_term || !(1..=tokens).all(once) || stray {
        return Err(PolishFail::Term);
    }
    let exempt = !input.contains(char::is_whitespace) || input.chars().any(unspaced);
    let words = content(input);
    if !exempt && words.len() >= 4 {
        let kept = content(reply);
        let overlap = words.iter().filter(|w| kept.contains(*w)).count();
        if overlap * 10 < words.len() * 3 {
            return Err(PolishFail::Overlap);
        }
    }
    Ok(())
}

/// The estimate of rule 7.25.2 in milliseconds; `None`: a rate is unknown.
pub fn estimate_ms(
    prompt_tokens: u64,
    output_tokens: u64,
    read_mtps: Option<u32>,
    write_mtps: Option<u32>,
) -> Option<u64> {
    let (read, write) = (
        read_mtps.filter(|r| *r > 0)?,
        write_mtps.filter(|w| *w > 0)?,
    );
    let ms = |tokens: u64, rate: u32| u128::from(tokens) * 1_000_000 / u128::from(rate);
    u64::try_from(ms(prompt_tokens, read) + ms(output_tokens, write)).ok()
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
