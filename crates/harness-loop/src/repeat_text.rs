// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Repeated text: one reply step's answer text, watched as it streams.
//! Every window of 50 characters is hashed with where it starts; when one
//! window comes back ten times close together, the reply is looping.
//! Code blocks are not watched, and lists, tables and headings start the
//! watch again, so text that is meant to look alike is never stopped.

use crate::repeat::hash;
use std::collections::{BTreeMap, VecDeque};

/// Characters in a window.
const WINDOW: usize = 50;
/// Positions further back than this many characters are dropped.
const HORIZON: u32 = 5_000;
/// Positions of one window that make a loop.
const TIMES: usize = 10;
/// The most characters between two positions of a loop, on average.
const SPACING: u32 = 250;

/// What the start of a line makes of it.
enum Kind {
    /// Not known yet: more characters are needed.
    Open,
    /// Ordinary text.
    Plain,
    /// A list item, a table row or a heading: the watch starts again.
    Restart,
    /// A code fence: the watch starts again, and code is not watched.
    Fence,
}

fn kind(line: &str) -> Kind {
    let t = line.trim_start_matches(' ');
    let mut chars = t.chars();
    let Some(first) = chars.next() else {
        return Kind::Open;
    };
    if t.starts_with("```") {
        return Kind::Fence;
    }
    match first {
        '`' if "```".starts_with(t) => Kind::Open,
        '|' | '#' => Kind::Restart,
        '-' | '*' | '+' => match chars.next() {
            None => Kind::Open,
            Some(' ') => Kind::Restart,
            Some(_) => Kind::Plain,
        },
        c if c.is_ascii_digit() => {
            let rest = t.trim_start_matches(|c: char| c.is_ascii_digit());
            match rest {
                "" | "." => Kind::Open,
                r if r.starts_with(". ") => Kind::Restart,
                _ => Kind::Plain,
            }
        }
        _ => Kind::Plain,
    }
}

/// Watches one step's answer text (rules 23.1 to 23.6).
#[derive(Clone, Debug, Default)]
pub struct Watch {
    /// The last characters tracked, at most `WINDOW`.
    window: VecDeque<char>,
    /// Where each window hash started, oldest first.
    seen: BTreeMap<u64, Vec<u32>>,
    in_fence: bool,
    /// Characters taken so far.
    pos: u32,
    /// The byte offset of each character taken.
    offsets: Vec<usize>,
    bytes: usize,
    /// Past the start of the current line, whose kind is known.
    mid_line: bool,
    /// The current line is a fence line: not tracked.
    skip_line: bool,
    /// The start of the current line while its kind is not known.
    line: Vec<(char, u32)>,
    /// A loop was reported.
    found: bool,
}

impl Watch {
    /// Takes the next text delta. `Some(n)`: a loop was found and the
    /// reply is to be cut to its first `n` bytes.
    pub fn push(&mut self, delta: &str) -> Option<usize> {
        if self.found {
            return None;
        }
        for c in delta.chars() {
            let at = self.pos;
            self.offsets.push(self.bytes);
            self.bytes += c.len_utf8();
            self.pos += 1;
            if let Some(cut) = self.take(c, at) {
                self.found = true;
                let cut = self.offsets.get(cut as usize).copied();
                return Some(cut.unwrap_or(self.bytes));
            }
        }
        None
    }

    /// One character at position `at`; a loop gives the character count
    /// to cut the reply to.
    fn take(&mut self, c: char, at: u32) -> Option<u32> {
        let mut cut = None;
        if self.mid_line {
            cut = self.track(c, at);
        } else {
            self.line.push((c, at));
            let text: String = self.line.iter().map(|(c, _)| *c).collect();
            let kind = match kind(&text) {
                Kind::Open if c == '\n' => Kind::Plain,
                k => k,
            };
            match kind {
                Kind::Open => return None,
                Kind::Fence => {
                    self.in_fence = !self.in_fence;
                    self.restart();
                    self.skip_line = true;
                    self.line.clear();
                }
                Kind::Restart | Kind::Plain => {
                    if matches!(kind, Kind::Restart) {
                        self.restart();
                    }
                    for (c, at) in std::mem::take(&mut self.line) {
                        cut = cut.or(self.track(c, at));
                    }
                }
            }
            self.mid_line = true;
        }
        if c == '\n' {
            self.mid_line = false;
            self.skip_line = false;
        }
        cut
    }

    fn restart(&mut self) {
        self.window.clear();
        self.seen.clear();
    }

    fn track(&mut self, c: char, at: u32) -> Option<u32> {
        if self.in_fence || self.skip_line {
            return None;
        }
        self.window.push_back(c);
        if self.window.len() > WINDOW {
            self.window.pop_front();
        }
        if self.window.len() < WINDOW {
            return None;
        }
        let start = at + 1 - WINDOW as u32;
        if start % 1_024 == 0 {
            for list in self.seen.values_mut() {
                list.retain(|q| start - q <= HORIZON);
            }
            self.seen.retain(|_, list| !list.is_empty());
        }
        // A drawn line (`-----`, `=====`) is one mark over and over: no loop.
        let first = self.window[0];
        if !first.is_alphanumeric() && self.window.iter().all(|c| *c == first) {
            return None;
        }
        let text: String = self.window.iter().collect();
        let list = self.seen.entry(hash(text.as_bytes())).or_default();
        list.retain(|q| start - q <= HORIZON);
        list.push(start);
        let last = list.get(list.len().checked_sub(TIMES)?..)?;
        let (oldest, newest) = (last[0], last[TIMES - 1]);
        if (newest - oldest) / (TIMES as u32 - 1) > SPACING {
            return None;
        }
        let period = last[1] - last[0];
        Some(oldest + 2 * period)
    }
}
