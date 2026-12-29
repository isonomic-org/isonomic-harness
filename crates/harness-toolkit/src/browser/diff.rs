// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an action added to a page: the new lines of its text, each run
//! under the line that gives it context.

use super::text::is_heading;
use std::collections::BTreeMap;

/// The new lines of a page text.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Diff {
    /// Context lines as they are, new lines with `+ ` in front, in page
    /// order.
    pub lines: Vec<String>,
    /// New lines left out by the limits.
    pub more: usize,
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Lines of `after` that are not in `before`: whole lines, indentation
/// included, each line of `before` matching one of `after`. Above each
/// run of new lines comes its context line once: the nearest earlier
/// line of `after` with smaller indentation that is not new, or else the
/// nearest earlier heading. Lines are added while the output stays within
/// `max_bytes` and `max_lines`; the new lines left out are counted.
pub fn new_lines(before: &str, after: &str, max_bytes: usize, max_lines: usize) -> Diff {
    let mut left: BTreeMap<&str, usize> = BTreeMap::new();
    for l in before.lines() {
        *left.entry(l).or_default() += 1;
    }
    let lines: Vec<&str> = after.lines().collect();
    let new: Vec<bool> = lines
        .iter()
        .map(|l| match left.get_mut(l) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        })
        .collect();
    let mut out = Diff::default();
    let (mut bytes, mut full, mut last_context) = (0, false, None);
    let add = |out: &mut Diff, line: String, bytes: &mut usize| -> bool {
        let size = line.len() + 1;
        if *bytes + size > max_bytes || out.lines.len() + 1 > max_lines {
            return false;
        }
        *bytes += size;
        out.lines.push(line);
        true
    };
    for (i, l) in lines.iter().enumerate() {
        if !new[i] {
            continue;
        }
        if full {
            out.more += 1;
            continue;
        }
        let starts_run = i == 0 || !new[i - 1];
        if starts_run {
            let mine = indent(l);
            let context = (0..i)
                .rev()
                .find(|&j| !new[j] && indent(lines[j]) < mine)
                .or_else(|| (0..i).rev().find(|&j| !new[j] && is_heading(lines[j])));
            if let Some(j) = context.filter(|j| last_context != Some(*j)) {
                if !add(&mut out, lines[j].to_owned(), &mut bytes) {
                    full = true;
                    out.more += 1;
                    continue;
                }
                last_context = Some(j);
            }
        }
        if !add(&mut out, format!("+ {l}"), &mut bytes) {
            full = true;
            out.more += 1;
        }
    }
    out
}
