// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The closing sentence of an edit that matched nowhere: the edit may
//! already be applied, or these are the file's lines `find` comes
//! closest to, or copy it from the file.

use super::ladder::normalise;
use super::lines::display_starts;
use super::text::clip;
use std::collections::HashMap;

/// Most file lines indexed for one key.
const PER_KEY: usize = 50;
/// Most closest lines shown.
const SHOWN: usize = 12;
/// The most of a line shown.
const LINE_MAX: usize = 200;

fn key(line: &str) -> String {
    normalise(line)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The closing sentence of `files.no_match`, within `room` bytes, cut at
/// a line boundary.
pub fn miss_hint(content: &str, find: &str, replace: &str, room: usize) -> String {
    let wanted = replace.trim();
    if wanted.len() >= 20 && normalise(content).contains(&normalise(wanted)) {
        return " replace is already in the file; the edit may already be applied.".into();
    }
    let lines: Vec<&str> = content.lines().collect();
    let mut index: HashMap<String, Vec<usize>> = HashMap::new();
    for (j, l) in lines.iter().enumerate() {
        let at = index.entry(key(l)).or_default();
        if at.len() < PER_KEY {
            at.push(j);
        }
    }
    let wanted: Vec<&str> = find.lines().collect();
    let voters: Vec<(usize, String)> = wanted
        .iter()
        .enumerate()
        .filter(|(_, l)| l.chars().any(char::is_alphanumeric))
        .map(|(i, l)| (i, key(l)))
        .collect();
    let mut votes: HashMap<usize, usize> = HashMap::new();
    for (i, k) in &voters {
        for j in index.get(k).map_or(&[][..], Vec::as_slice) {
            if let Some(start) = j.checked_sub(*i) {
                *votes.entry(start).or_default() += 1;
            }
        }
    }
    let best = votes
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)));
    let need = voters.len().div_ceil(2).max(1);
    let plain = " Copy it from the file.".to_owned();
    let Some((start, _)) = best.filter(|(_, n)| *n >= need) else {
        return plain;
    };
    // Display-line numbers: the first piece of each whole line.
    let starts = display_starts(content);
    let mut out = String::from(" The closest lines are:\n");
    let end = (start + wanted.len()).min(lines.len()).min(start + SHOWN);
    for (j, line) in lines.iter().enumerate().take(end).skip(start) {
        let row = format!(
            "{}: {}\n",
            starts.get(j).copied().unwrap_or(j + 1),
            clip(line, LINE_MAX)
        );
        if out.len() + row.len() > room {
            break;
        }
        out.push_str(&row);
    }
    if out.len() > room || !out.contains(':') || out.ends_with("are:\n") {
        return plain;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_endings() {
        let applied = miss_hint(
            "let total = compute(a, b);\n",
            "let total = compute(a);",
            "let total = compute(a, b);",
            4096,
        );
        assert_eq!(
            applied,
            " replace is already in the file; the edit may already be applied."
        );
        let close = miss_hint(
            "alpha\nbeta one\ngamma two\ndelta\n",
            "beta one\ngamma 2",
            "x",
            4096,
        );
        assert_eq!(
            close,
            " The closest lines are:\n2: beta one\n3: gamma two\n"
        );
        assert_eq!(
            miss_hint("one\ntwo\nthree\n", "one\nxx\nyy\nzz", "q", 4096),
            " Copy it from the file."
        );
    }
}
