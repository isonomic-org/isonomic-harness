// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a call wrote, read with care (`docs/tools.md`): a tool name spelled
//! another way is matched to the tool it spells, a near name is offered as
//! a hint, and the input text is read with two small repairs, told apart
//! from text that was cut off. A call written as reply text is found in
//! `repair/text.rs`.

use crate::results::head;
use harness_core::*;

mod text;
pub use text::{text_calls, without_calls, LiveReply, LiveText, TextCall, REPAIRED, UNNAMED};

/// The most of a bad input text quoted back.
const QUOTED: usize = 80;

/// A spelling of one of `names`, or `None`. Tried in order, first match
/// wins: cut at the first quote or angle bracket; lower case; hyphens and
/// spaces to underscores; CamelCase to snake case; a trailing `_tool`,
/// `-tool` or `tool` taken off, up to twice, with the earlier steps again.
pub fn repair_name<'a>(written: &str, names: &'a [String]) -> Option<&'a str> {
    let find = |w: &str| names.iter().find(|n| n.as_str() == w).map(String::as_str);
    let mut w: String = written
        .split(['"', '\'', '`', '<', '>'])
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    for round in 0..3 {
        if let Some(n) = find(&w) {
            return Some(n);
        }
        let lower = w.to_lowercase();
        if let Some(n) = find(&lower) {
            return Some(n);
        }
        let under = lower.replace(['-', ' '], "_");
        if let Some(n) = find(&under) {
            return Some(n);
        }
        let snake = snake_case(&w).replace(['-', ' '], "_");
        if let Some(n) = find(&snake) {
            return Some(n);
        }
        if round == 2 {
            break;
        }
        let stripped = ["_tool", "-tool", "tool"]
            .iter()
            .find_map(|s| snake.strip_suffix(s))
            .filter(|s| !s.is_empty());
        match stripped {
            Some(s) => w = s.to_string(),
            None => break,
        }
    }
    None
}

/// `ReadFile` as `read_file`: an underscore before each capital that
/// follows a lower-case letter or digit, all lower case.
fn snake_case(s: &str) -> String {
    let mut out = String::new();
    let mut prev_low = false;
    for c in s.chars() {
        if c.is_uppercase() && prev_low {
            out.push('_');
        }
        prev_low = c.is_lowercase() || c.is_ascii_digit();
        out.extend(c.to_lowercase());
    }
    out
}

/// Up to two of `names` within edit distance 2 of `written` or sharing a
/// word of 3 letters or more with it, nearest first, then in list order.
pub fn hint<'a>(written: &str, names: &'a [String]) -> Vec<&'a str> {
    let w = snake_case(written).replace(['-', ' '], "_");
    let words = |s: &str| -> Vec<String> {
        s.split('_')
            .filter(|p| p.len() >= 3)
            .map(String::from)
            .collect()
    };
    let mine = words(&w);
    let mut near: Vec<(usize, usize, &str)> = names
        .iter()
        .enumerate()
        .filter_map(|(i, n)| {
            let d = distance(&w, n);
            let shares = words(n).iter().any(|p| mine.contains(p));
            (d <= 2 || shares).then_some((d, i, n.as_str()))
        })
        .collect();
    near.sort();
    near.into_iter().take(2).map(|(_, _, n)| n).collect()
}

/// Edit distance, by characters.
pub fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != *cb)).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

/// A call's input text, read.
#[derive(Clone, Debug, PartialEq)]
pub enum InputText {
    /// It parsed. `repaired` is `Some("fence")` or `Some("comma")` when a
    /// repair was needed.
    Parsed {
        /// The input.
        input: Value,
        /// The repair it needed, if any.
        repaired: Option<&'static str>,
    },
    /// Empty or white space only: the empty object.
    Empty,
    /// It ends before its input ended.
    Cut,
    /// Not JSON: its first 80 bytes, cut on a character boundary.
    Bad(String),
}

impl InputText {
    /// The input the call runs with, when there is one.
    pub fn input(&self) -> Option<Value> {
        match self {
            InputText::Parsed { input, .. } => Some(input.clone()),
            InputText::Empty => Some(Value::Object(Default::default())),
            _ => None,
        }
    }
}

/// Read a call's input text. `reply_cut`: the reply stopped at the output
/// limit. Text that parses is used as it is; else a Markdown fence around
/// it, or one trailing comma before the closing brace, is taken off when
/// that makes it parse; else it is cut off when the reply was cut or the
/// text does not end with `}` or `]`; else it is not JSON.
pub fn parse_input(text: &str, reply_cut: bool) -> InputText {
    let t = text.trim();
    if t.is_empty() {
        return InputText::Empty;
    }
    if let Some(input) = Value::parse_json(t) {
        return InputText::Parsed {
            input,
            repaired: None,
        };
    }
    let repairs: [(&'static str, Option<String>); 2] =
        [("fence", unfence(t)), ("comma", uncomma(t))];
    for (name, fixed) in repairs {
        if let Some(input) = fixed.as_deref().and_then(Value::parse_json) {
            return InputText::Parsed {
                input,
                repaired: Some(name),
            };
        }
    }
    if reply_cut || !(t.ends_with('}') || t.ends_with(']')) {
        return InputText::Cut;
    }
    InputText::Bad(head(t, QUOTED).to_string())
}

/// The text inside a Markdown code fence, when the whole text is one.
fn unfence(t: &str) -> Option<String> {
    let body = t.strip_prefix("```")?.strip_suffix("```")?;
    let body = body.split_once('\n').map_or(body, |(lang, rest)| {
        match lang.trim().chars().all(|c| c.is_ascii_alphanumeric()) {
            true => rest,
            false => body,
        }
    });
    Some(body.trim().to_string())
}

/// The text with one comma before its last closing brace taken off.
fn uncomma(t: &str) -> Option<String> {
    let body = t.strip_suffix('}')?.trim_end();
    let body = body.strip_suffix(',')?;
    Some(format!("{body}}}"))
}

/// The text of `tool.cut` for a call to `tool`.
pub fn cut_text(tool: &str) -> String {
    let mut t = format!(
        "The call to {tool} was cut off before its input ended. Make the call again with a \
         shorter input."
    );
    if tool == "write_file" {
        t.push_str(" Write the file in parts with append.");
    }
    t
}
