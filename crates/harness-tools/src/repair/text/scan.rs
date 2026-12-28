// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one reading of reply text for calls, left to right, that can stop
//! where the text so far does not settle what comes next and go on from
//! there when more arrives. Each byte is looked at a bounded number of
//! times while the text streams, so a long reply costs time in its length.
//! Read to the end, it gives the calls the whole text holds; stopped, it
//! tells how far the text is certainly reply text.

use std::ops::Range;

pub(super) const OPEN: &str = "<tool_call>";
pub(super) const CLOSE: &str = "</tool_call>";
pub(super) const FUNCTION: &str = "<function=";
pub(super) const FUNCTION_END: &str = "</function>";

/// A call the scan settled.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Found {
    /// The call as written, with the closing tag of its wrapper.
    pub(super) block: Range<usize>,
    /// What is read for its name and input.
    pub(super) body: Range<usize>,
    /// The bytes it takes out of the reply, with the white space its
    /// removal leaves.
    pub(super) span: Range<usize>,
}

/// Where the scan is.
#[derive(Clone, Debug, Default, PartialEq)]
enum Mode {
    /// Reply text; the cursor is settled.
    #[default]
    Text,
    /// In a fence of `n` of `tick`; the cursor at a line's start, or in
    /// the fence's own line while `opening`.
    Fence { tick: u8, n: usize, opening: bool },
    /// After a run of `n` backticks at `open`, looking for one as long
    /// that closes it; `marker` is the first call tag seen past it.
    Inline {
        open: usize,
        n: usize,
        marker: Option<usize>,
    },
    /// In a call that opened with `<tool_call>` at `start`.
    Wrapped { start: usize },
    /// In a call that opened with `<function=` at `start`.
    Bare { start: usize },
    /// A bare call read to its end, maybe followed by a stray closing tag.
    Tail { start: usize, body: Range<usize> },
    /// A call that ended; the white space after it being passed.
    After {
        block: Range<usize>,
        body: Range<usize>,
    },
}

/// The scan of one block of reply text.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Scan {
    /// The cursor: what is before it was looked at.
    at: usize,
    mode: Mode,
    /// The calls settled, in order.
    pub(super) calls: Vec<Found>,
}

/// Whether a line start opens a fence: its fence character, length and
/// the bytes up to the end of the fence; `None` to wait for more text.
enum Opens {
    Fence(u8, usize, usize),
    No,
    Wait,
}

impl Scan {
    /// Read on in `text`, which starts with all the scan read before.
    /// `end`: no more text comes.
    pub(super) fn read(&mut self, text: &str, end: bool) {
        while self.step(text, end) {}
    }

    /// Up to where `text`, as far as it is read, is reply text in every
    /// reading the rest of it could give.
    pub(super) fn sure(&self, len: usize) -> usize {
        match &self.mode {
            Mode::Text => self.at,
            Mode::Fence { .. } => len,
            Mode::Inline { marker, .. } => marker.unwrap_or(self.at),
            Mode::Wrapped { start } | Mode::Bare { start } | Mode::Tail { start, .. } => *start,
            Mode::After { block, .. } => block.start,
        }
    }

    /// One move; `false` when nothing more can be settled now.
    fn step(&mut self, text: &str, end: bool) -> bool {
        let b = text.as_bytes();
        match self.mode.clone() {
            Mode::Text => self.text(b, end),
            Mode::Fence { tick, n, opening } => self.fence(b, end, tick, n, opening),
            Mode::Inline { open, n, marker } => self.inline(b, end, open, n, marker),
            Mode::Wrapped { start } => {
                let from = self.at.max(start + OPEN.len());
                let (close, found) = self.seek(b, from, CLOSE, end);
                let Some(c) = close else { return found };
                let block = start..(c + CLOSE.len()).min(b.len());
                self.at = block.end;
                let body = start + OPEN.len()..c;
                self.mode = Mode::After { block, body };
                true
            }
            Mode::Bare { start } => {
                let from = self.at.max(start + FUNCTION.len());
                let (close, found) = self.seek(b, from, FUNCTION_END, end);
                let Some(c) = close else { return found };
                let body = start..(c + FUNCTION_END.len()).min(b.len());
                self.at = body.end;
                self.mode = Mode::Tail { start, body };
                true
            }
            Mode::Tail { start, body } => {
                let j = self.at + blank(&text[self.at..]);
                let rest = &b[j..];
                if !end && (rest.is_empty() || CLOSE.as_bytes().starts_with(rest)) {
                    self.at = j;
                    return false;
                }
                // A closing tag of a wrapper that was never opened goes with it.
                let stop = match rest.starts_with(CLOSE.as_bytes()) {
                    true => j + CLOSE.len(),
                    false => body.end,
                };
                self.at = stop;
                self.mode = Mode::After {
                    block: start..stop,
                    body,
                };
                true
            }
            Mode::After { block, body } => {
                let j = self.at + blank(&text[self.at..]);
                self.at = j;
                if j == b.len() && !end {
                    return false;
                }
                let span = block.start..j;
                self.calls.push(Found { block, body, span });
                if j == b.len() {
                    self.trim_end_calls(text);
                }
                self.mode = Mode::Text;
                true
            }
        }
    }

    /// The calls that end the text, one after another with only white
    /// space between, take the white space before the first of them.
    fn trim_end_calls(&mut self, text: &str) {
        let trimmed = |at: usize| text[..at].trim_end().len();
        let mut k = self.calls.len() - 1;
        while k > 0 && self.calls[k - 1].span.end >= trimmed(self.calls[k].span.start) {
            k -= 1;
        }
        let before = k.checked_sub(1).map_or(0, |p| self.calls[p].span.end);
        let first = &mut self.calls[k].span;
        first.start = trimmed(first.start).max(before);
    }

    /// Plain text from the cursor to the next fence, code span or call.
    fn text(&mut self, b: &[u8], end: bool) -> bool {
        let mut i = self.at;
        while i < b.len() {
            if i == 0 || b[i - 1] == b'\n' {
                match opens(&b[i..], end) {
                    Opens::Wait => break,
                    Opens::Fence(tick, n, len) => {
                        self.at = i + len;
                        let opening = true;
                        self.mode = Mode::Fence { tick, n, opening };
                        return true;
                    }
                    Opens::No => {}
                }
            }
            match b[i] {
                b'`' => {
                    let n = run(b, i, b'`');
                    if i + n == b.len() && !end {
                        break;
                    }
                    self.at = i + n;
                    let (open, marker) = (i, None);
                    self.mode = Mode::Inline { open, n, marker };
                    return true;
                }
                b'<' => match tag(&b[i..], end) {
                    None => break,
                    Some(None) => i += 1,
                    Some(Some(wrapped)) => {
                        self.at = i;
                        self.mode = match wrapped {
                            true => Mode::Wrapped { start: i },
                            false => Mode::Bare { start: i },
                        };
                        return true;
                    }
                },
                _ => i += 1,
            }
        }
        self.at = i;
        false
    }

    /// Lines of a fence until one closes it: only its character, at least
    /// as many as opened it. A fence never closed runs to the end.
    fn fence(&mut self, b: &[u8], end: bool, tick: u8, n: usize, mut opening: bool) -> bool {
        loop {
            let Some(nl) = b[self.at..].iter().position(|&c| c == b'\n') else {
                if end {
                    self.at = b.len();
                }
                self.mode = Mode::Fence { tick, n, opening };
                return false;
            };
            let line = &b[self.at..self.at + nl];
            self.at += nl + 1;
            if !opening && closes(line, tick, n) {
                self.mode = Mode::Text;
                return true;
            }
            opening = false;
        }
    }

    /// Past an inline run: its close, or, at the end without one, the run
    /// read as plain text and the scan going on after it.
    fn inline(
        &mut self,
        b: &[u8],
        end: bool,
        open: usize,
        n: usize,
        mut marker: Option<usize>,
    ) -> bool {
        let mut i = self.at;
        while i < b.len() {
            match b[i] {
                b'`' => {
                    let r = run(b, i, b'`');
                    if i + r == b.len() && !end {
                        break;
                    }
                    if r == n {
                        self.at = i + r;
                        self.mode = Mode::Text;
                        return true;
                    }
                    i += r;
                }
                b'<' if marker.is_none() => match tag(&b[i..], end) {
                    None => break,
                    Some(t) => {
                        marker = t.map(|_| i);
                        i += 1;
                    }
                },
                _ => i += 1,
            }
        }
        if end {
            self.at = open + n;
            self.mode = Mode::Text;
            return true;
        }
        self.at = i;
        self.mode = Mode::Inline { open, n, marker };
        false
    }

    /// Where `needle` starts at or after `from`. Not found: at the end the
    /// call runs to it; else the cursor waits where it could still start.
    fn seek(&mut self, b: &[u8], from: usize, needle: &str, end: bool) -> (Option<usize>, bool) {
        let n = needle.as_bytes();
        let hit = b[from.min(b.len())..].windows(n.len()).position(|w| w == n);
        match (hit, end) {
            (Some(k), _) => (Some(from + k), true),
            (None, true) => (Some(b.len()), true),
            (None, false) => {
                self.at = b.len().saturating_sub(n.len() - 1).max(from);
                (None, false)
            }
        }
    }
}

/// The bytes of white space `s` starts with.
fn blank(s: &str) -> usize {
    s.len() - s.trim_start().len()
}

/// The length of the run of `c` at `i`.
fn run(b: &[u8], i: usize, c: u8) -> usize {
    b[i..].iter().take_while(|&&x| x == c).count()
}

/// Whether a line start opens a fence: up to three spaces, then three or
/// more backticks or tildes.
fn opens(s: &[u8], end: bool) -> Opens {
    let indent = s.iter().take(4).take_while(|&&c| c == b' ').count();
    if indent == s.len() {
        return if end { Opens::No } else { Opens::Wait };
    }
    let tick = s[indent];
    if indent > 3 || !(tick == b'`' || tick == b'~') {
        return Opens::No;
    }
    let n = run(s, indent, tick);
    match (indent + n == s.len() && !end, n >= 3) {
        (true, _) => Opens::Wait,
        (false, true) => Opens::Fence(tick, n, indent + n),
        (false, false) => Opens::No,
    }
}

/// Whether a fence line closes a fence of `n` of `tick`.
fn closes(line: &[u8], tick: u8, n: usize) -> bool {
    let l = line.trim_ascii();
    l.len() >= n && l.iter().all(|&c| c == tick)
}

/// At a `<`: `Some(Some(wrapped))` when a call opens here, `Some(None)`
/// when none does, `None` when the text so far could still open one.
fn tag(s: &[u8], end: bool) -> Option<Option<bool>> {
    let (open, function) = (OPEN.as_bytes(), FUNCTION.as_bytes());
    if s.starts_with(open) {
        return Some(Some(true));
    }
    if s.starts_with(function) {
        return Some(Some(false));
    }
    let could = open.starts_with(s) || function.starts_with(s);
    match could && !end {
        true => None,
        false => Some(None),
    }
}
