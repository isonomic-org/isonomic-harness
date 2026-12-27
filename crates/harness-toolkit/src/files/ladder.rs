// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The match ladder `edit_file` uses to find the one place to replace
//! (`docs/kits.md`). Each step is tried only when the stricter ones found
//! nothing, and each must find exactly one place: exact text, then whole
//! lines ignoring trailing spaces, then whole lines ignoring spaces at both
//! ends, then whole lines with typographic punctuation folded to ASCII.
//!
//! Steps two to four, the punctuation table and their test cases are
//! ported from R1 at its pinned commit (Apache-2.0); see
//! THIRD-PARTY-NOTICES.md. R1's tests are parity vectors in
//! `tests/parity/R1/`. Unlike R1, which takes the first match, a step that
//! matches more than one place stops the ladder (deviation: see
//! `docs/kits-deviations.md`).

use super::indent;
use super::lines::{Line, Source};
use std::borrow::Cow;

/// Which step found the place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The exact text.
    Exact,
    /// Whole lines, ignoring trailing spaces.
    TrimEnd,
    /// Whole lines, ignoring spaces at both ends.
    Trim,
    /// Whole lines, with typographic dashes, quotes and spaces folded.
    Normalised,
}

/// What the ladder found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// Exactly one place: the new content, the step, and the first line
    /// replaced (from 1).
    One {
        /// The content with the place replaced.
        text: String,
        /// The step that found it.
        step: Step,
        /// The first line replaced, from 1.
        line: usize,
        /// The replacement was moved to the file's indentation.
        indent: bool,
    },
    /// Nowhere.
    None,
    /// More than one place, at these lines (from 1), at the first step
    /// that matched anything.
    Many(Vec<usize>),
}

/// Fold common typographic punctuation to ASCII after trimming, so text
/// typed in plain ASCII still finds lines with dashes, curly quotes or odd
/// spaces. The table is R1's.
pub(crate) fn normalise(s: &str) -> String {
    s.trim()
        .chars()
        .map(|c| match c {
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2015}'
            | '\u{2212}' => '-',
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => '\'',
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' => '"',
            '\u{00A0}' | '\u{2002}' | '\u{2003}' | '\u{2004}' | '\u{2005}' | '\u{2006}'
            | '\u{2007}' | '\u{2008}' | '\u{2009}' | '\u{200A}' | '\u{202F}' | '\u{205F}'
            | '\u{3000}' => ' ',
            other => other,
        })
        .collect()
}

/// How a step reads a line before it compares: two lines are the same
/// at a step when their keys are equal.
type Key = for<'a> fn(&'a str) -> Cow<'a, str>;

/// Counts the steps of the searches below in tests, so a test can bound
/// the work done instead of the time taken.
#[cfg(test)]
mod work {
    use std::cell::Cell;
    thread_local!(static STEPS: Cell<u64> = const { Cell::new(0) });
    pub fn tick() {
        STEPS.with(|s| s.set(s.get() + 1));
    }
    pub fn take() -> u64 {
        STEPS.with(|s| s.replace(0))
    }
}
#[cfg(not(test))]
mod work {
    pub fn tick() {}
}

/// Every start index where `pattern` matches `lines`, key for key. Like
/// R1's search, a pattern longer than the input matches nowhere. R1 tries
/// each start in turn; this is one pass with a failure table, so the work
/// grows with the file plus the pattern, not with their product.
fn starts(lines: &[Cow<'_, str>], pattern: &[Cow<'_, str>]) -> Vec<usize> {
    if pattern.is_empty() || pattern.len() > lines.len() {
        return Vec::new();
    }
    let mut back = vec![0; pattern.len()];
    let mut k = 0;
    for i in 1..pattern.len() {
        work::tick();
        while k > 0 && pattern[i] != pattern[k] {
            work::tick();
            k = back[k - 1];
        }
        if pattern[i] == pattern[k] {
            k += 1;
        }
        back[i] = k;
    }
    let mut out = Vec::new();
    let mut k = 0;
    for (i, line) in lines.iter().enumerate() {
        work::tick();
        while k > 0 && *line != pattern[k] {
            work::tick();
            k = back[k - 1];
        }
        if *line == pattern[k] {
            k += 1;
        }
        if k == pattern.len() {
            out.push(i + 1 - k);
            k = back[k - 1];
        }
    }
    out
}

/// Each line's key at a step.
fn keys<'a>(lines: &[&'a str], key: Key) -> Vec<Cow<'a, str>> {
    lines.iter().map(|l| key(l)).collect()
}

/// Every byte offset where `find` occurs, overlapping ones included.
fn occurrences(content: &str, find: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = content[from..].find(find).map(|i| i + from) {
        work::tick();
        out.push(at);
        let step = content[at..].chars().next().map_or(1, char::len_utf8);
        from = at + step;
    }
    out
}

/// The byte offset each of the file's lines starts at.
fn line_starts(source: &Source<'_>) -> Vec<usize> {
    let mut at = 0;
    source
        .lines
        .iter()
        .map(|l| {
            work::tick();
            let start = at;
            at += l.text.len() + l.ending.map_or(0, |e| e.as_str().len());
            start
        })
        .collect()
}

/// The line (from 1) that byte offset `at` falls on.
fn line_of(starts: &[usize], at: usize) -> usize {
    work::tick();
    starts.partition_point(|&s| s <= at).max(1)
}

/// Put `replace` at every place (not overlapping, from the start) that
/// holds `find` exactly, each fitted to the file's line endings as
/// [`replace_one`] fits its one place. The new content, how many places,
/// and the byte offset of the first in the new content.
pub fn replace_all(content: &str, find: &str, replace: &str) -> (String, usize, usize) {
    if find.is_empty() {
        return (content.to_owned(), 0, 0);
    }
    let source = Source::parse(content);
    let mut text = String::with_capacity(content.len());
    let (mut count, mut first, mut last) = (0, 0, 0);
    for (at, _) in content.match_indices(find) {
        work::tick();
        text.push_str(&content[last..at]);
        if count == 0 {
            first = text.len();
        }
        let around = (&content[..at], &content[at + find.len()..]);
        text.push_str(&with_endings(&source, replace, around));
        last = at + find.len();
        count += 1;
    }
    text.push_str(&content[last..]);
    (text, count, first)
}

/// Find the one place `find` names in `content` and put `replace` there.
/// An empty `find` matches nowhere. Line numbers are the file's own lines,
/// from 1.
pub fn replace_one(content: &str, find: &str, replace: &str) -> Found {
    if find.is_empty() {
        return Found::None;
    }
    let source = Source::parse(content);
    let offsets = line_starts(&source);
    match occurrences(content, find).as_slice() {
        [at] => {
            let line = line_of(&offsets, *at);
            let (from, fitted) = widened(content, offsets[line - 1], *at, find, replace);
            let replace = fitted.as_deref().unwrap_or(replace);
            let mut text = String::with_capacity(content.len() + replace.len());
            text.push_str(&content[..from]);
            let around = (&content[..from], &content[at + find.len()..]);
            text.push_str(&with_endings(&source, replace, around));
            text.push_str(&content[at + find.len()..]);
            return Found::One {
                text,
                step: Step::Exact,
                line,
                indent: fitted.is_some(),
            };
        }
        [] => {}
        many => return Found::Many(many.iter().map(|&at| line_of(&offsets, at)).collect()),
    }

    // A byte order mark is not part of the first line: the line steps
    // leave it out of what they compare, and it stays in front.
    let Some(rest) = content.strip_prefix('\u{FEFF}') else {
        return lines_ladder(&source, find, replace, "");
    };
    let find = find.strip_prefix('\u{FEFF}').unwrap_or(find);
    let replace = replace.strip_prefix('\u{FEFF}').unwrap_or(replace);
    lines_ladder(&Source::parse(rest), find, replace, "\u{FEFF}")
}

/// Steps two to four, over the file's lines; `mark` goes in front of
/// the result.
fn lines_ladder(source: &Source<'_>, find: &str, replace: &str, mark: &str) -> Found {
    let lines = source.texts();
    let pattern = Source::parse(find).texts();
    let steps: [(Step, Key); 3] = [
        (Step::TrimEnd, |l| Cow::Borrowed(l.trim_end())),
        (Step::Trim, |l| Cow::Borrowed(l.trim())),
        (Step::Normalised, |l| Cow::Owned(normalise(l))),
    ];
    for (step, key) in steps {
        match starts(&keys(&lines, key), &keys(&pattern, key)).as_slice() {
            [] => continue,
            [i] => {
                let fitted = match step {
                    Step::TrimEnd => None,
                    _ => refit(&lines[*i..*i + pattern.len()], find, replace),
                };
                let replace = fitted.as_deref().unwrap_or(replace);
                return Found::One {
                    text: format!("{mark}{}", splice(source, *i, pattern.len(), replace)),
                    step,
                    line: i + 1,
                    indent: fitted.is_some(),
                };
            }
            many => return Found::Many(many.iter().map(|i| i + 1).collect()),
        }
    }
    Found::None
}

/// For an exact match that starts inside its line's leading white space:
/// the match widened to the line start and `replace` moved to the line's
/// indentation. Otherwise the match as it is and `None`.
fn widened(
    content: &str,
    line_start: usize,
    at: usize,
    find: &str,
    replace: &str,
) -> (usize, Option<String>) {
    let before = &content[line_start..at];
    let first = find.split('\n').next().unwrap_or("");
    if before.is_empty() || !before.bytes().all(|b| b == b' ' || b == b'\t') || indent::blank(first)
    {
        return (at, None);
    }
    let f = indent::lead(&content[line_start..]);
    let fitted = indent::fit(replace, indent::lead(first), f);
    // Widening that changes nothing is no adjustment.
    match fitted == format!("{before}{replace}") {
        true => (at, None),
        false => (line_start, Some(fitted)),
    }
}

/// `replace` moved from find's indentation to that of the matched lines,
/// when they differ and the move changes it.
fn refit(matched: &[&str], find: &str, replace: &str) -> Option<String> {
    let f = matched
        .iter()
        .find(|l| !indent::blank(l))
        .map_or("", |l| indent::lead(l));
    let q = indent::first_lead(find);
    if f == q {
        return None;
    }
    Some(indent::fit(replace, q, f)).filter(|r| r != replace)
}

/// `replace` with its line endings made the file's preferred one, as
/// `splice` does for inserted lines. A file with no line endings takes
/// `replace` as it is. Where the place found starts or ends inside a CRLF
/// pair (`around` is the text before and after it), the half of the pair
/// at that edge of `replace` stays as it is, so the pair stays whole.
fn with_endings<'a>(source: &Source<'_>, replace: &'a str, around: (&str, &str)) -> Cow<'a, str> {
    if source.lines.iter().all(|l| l.ending.is_none()) {
        return Cow::Borrowed(replace);
    }
    let lead = match replace.starts_with('\n') && around.0.ends_with('\r') {
        true => 1,
        false => 0,
    };
    let trail = match replace.ends_with('\r') && around.1.starts_with('\n') {
        true => 1,
        false => 0,
    };
    let Some(body) = replace.get(lead..replace.len().saturating_sub(trail).max(lead)) else {
        return Cow::Borrowed(replace);
    };
    let lines = Source::parse(body).lines;
    let ending = source.preferred.as_str();
    if lines
        .iter()
        .all(|l| l.ending.is_none_or(|e| e.as_str() == ending))
    {
        return Cow::Borrowed(replace);
    }
    let mut out = String::with_capacity(replace.len() + lines.len());
    out.push_str(&replace[..lead]);
    for l in &lines {
        out.push_str(l.text);
        if l.ending.is_some() {
            out.push_str(ending);
        }
    }
    out.push_str(&replace[replace.len() - trail..]);
    Cow::Owned(out)
}

/// Rebuild the file with lines `at..at + len` replaced by `replace`'s
/// lines. As in R1, unchanged lines keep their endings and inserted lines
/// take the file's preferred ending; unlike R1, the last inserted line ends
/// only where the last replaced line did, so no ending is added to a file.
fn splice(source: &Source<'_>, at: usize, len: usize, replace: &str) -> String {
    let mut out = String::new();
    let push = |out: &mut String, l: &Line<'_>| {
        out.push_str(l.text);
        if let Some(e) = l.ending {
            out.push_str(e.as_str());
        }
    };
    for l in &source.lines[..at] {
        push(&mut out, l);
    }
    let inserted = Source::parse(replace).texts();
    let last_ended = source.lines[at + len - 1].ending.is_some();
    for (n, text) in inserted.iter().enumerate() {
        out.push_str(text);
        if n + 1 < inserted.len() || last_ended {
            out.push_str(source.preferred.as_str());
        }
    }
    for l in &source.lines[at + len..] {
        push(&mut out, l);
    }
    out
}

#[cfg(test)]
#[path = "ladder_tests.rs"]
mod tests;
