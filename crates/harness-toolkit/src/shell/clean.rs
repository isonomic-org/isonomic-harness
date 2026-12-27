// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Output cleaning: terminal control removed and rewritten lines settled,
//! chunk by chunk, before output is fitted, kept or shown. Control
//! sequences go; a carriage return rewrites its line; a backspace takes
//! back a character; every other control character becomes U+FFFD.
//!
//! The cleaner hands back a line's text as soon as a chunk ends outside a
//! sequence, so a prompt without a line end is seen at once. A carriage
//! return or a backspace in a later chunk can then only take back text
//! not yet handed back: within one chunk the cleaner is exact.

/// The most bytes of an unfinished sequence the cleaner carries.
pub const CARRY_MAX: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Text,
    /// After ESC.
    Escape,
    /// Inside `ESC [`, until a byte from 0x40 to 0x7E.
    Csi,
    /// Inside `ESC ]`, until BEL or `ESC \`; true after an ESC.
    Osc(bool),
    /// After a carriage return, which a line feed drops.
    Return,
    /// Skipping a sequence that ran too long, up to the next line feed.
    Skip,
}

/// Removes terminal control from output, chunk by chunk. One per process
/// and one per foreground command.
#[derive(Clone, Debug, Default)]
pub struct Cleaner {
    state: State,
    /// The unfinished sequence, raw.
    carry: String,
    /// The open line's text not handed back yet.
    open: String,
}

impl Cleaner {
    /// A cleaner with nothing held.
    pub fn new() -> Self {
        Self::default()
    }

    /// The clean text this chunk completes. An open last line is held
    /// back only while a sequence or a carriage return is unfinished.
    pub fn push(&mut self, chunk: &str) -> String {
        let mut out = String::with_capacity(chunk.len());
        for c in chunk.chars() {
            self.take(c, &mut out);
        }
        if self.state == State::Text {
            out.push_str(&self.open);
            self.open.clear();
        }
        out
    }

    /// What is still held, at the end of the output. An unfinished
    /// sequence is dropped; a last carriage return discards its line.
    pub fn finish(&mut self) -> String {
        let out = match self.state {
            State::Return => String::new(),
            _ => std::mem::take(&mut self.open),
        };
        *self = Self::default();
        out
    }

    /// Bytes of an unfinished sequence held now; never over
    /// [`CARRY_MAX`].
    pub fn held(&self) -> usize {
        self.carry.len()
    }

    fn take(&mut self, c: char, out: &mut String) {
        match self.state {
            State::Skip => {
                if c == '\n' {
                    self.state = State::Text;
                }
            }
            State::Escape => {
                self.state = match c {
                    '[' => State::Csi,
                    ']' => State::Osc(false),
                    _ => State::Text,
                };
                self.carried(c);
            }
            State::Csi => {
                self.state = if ('\u{40}'..='\u{7e}').contains(&c) {
                    State::Text
                } else {
                    State::Csi
                };
                self.carried(c);
            }
            State::Osc(after_escape) => {
                self.state = match c {
                    '\u{7}' => State::Text,
                    '\\' if after_escape => State::Text,
                    _ => State::Osc(c == '\u{1b}'),
                };
                self.carried(c);
            }
            State::Return => {
                self.state = State::Text;
                if c != '\n' {
                    self.open.clear();
                }
                self.text(c, out);
            }
            State::Text => self.text(c, out),
        }
    }

    /// One character of a sequence: the carry grows, and a sequence that
    /// is over or too long is let go.
    fn carried(&mut self, c: char) {
        if self.state == State::Text {
            self.carry.clear();
            return;
        }
        self.carry.push(c);
        if self.carry.len() > CARRY_MAX {
            self.carry.clear();
            self.state = State::Skip;
        }
    }

    fn text(&mut self, c: char, out: &mut String) {
        match c {
            '\u{1b}' => {
                self.state = State::Escape;
                self.carry.push(c);
            }
            '\r' => self.state = State::Return,
            '\u{8}' => {
                self.open.pop();
            }
            '\n' => {
                out.push_str(&self.open);
                out.push('\n');
                self.open.clear();
            }
            '\t' => self.open.push(c),
            c if c < ' ' || c == '\u{7f}' => self.open.push('\u{fffd}'),
            c => self.open.push(c),
        }
    }
}

/// [`Cleaner`] over one whole text.
pub fn clean(text: &str) -> String {
    let mut c = Cleaner::new();
    let mut out = c.push(text);
    out.push_str(&c.finish());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-SHL-04-1
    #[test]
    fn colours_progress_lines_and_line_ends_are_cleaned() {
        assert_eq!(clean("\u{1b}[31mred\u{1b}[0m\n"), "red\n");
        assert_eq!(clean("10%\r50%\r100%\n"), "100%\n");
        assert_eq!(clean("a\r\nb\n"), "a\nb\n");
        assert_eq!(clean("ab\u{8}c"), "ac");
        assert_eq!(clean("x\u{7}y"), "x\u{fffd}y");
        assert_eq!(clean("\u{1b}]0;title\u{7}ok\n"), "ok\n");
        assert_eq!(
            clean("\u{1b}]8;;http://x\u{1b}\\link\u{1b}]8;;\u{1b}\\\n"),
            "link\n"
        );
        // ESC and one more character is a sequence of two.
        assert_eq!(clean("\u{1b}7plain\ttab\u{7f}"), "plain\ttab\u{fffd}");
        // A prompt is handed back at once; a sequence split over chunks
        // is carried.
        let mut c = Cleaner::new();
        assert_eq!(c.push("Continue? [y/N] "), "Continue? [y/N] ");
        assert_eq!(c.push("\u{1b}[3"), "");
        assert_eq!(c.held(), 3);
        assert_eq!(c.push("2mgreen\n"), "green\n");
        assert_eq!(c.held(), 0);
        // A sequence that runs past the carry is dropped with its line.
        let long = format!("\u{1b}[{}", "1;".repeat(200));
        assert_eq!(c.push(&long), "");
        assert!(c.held() <= CARRY_MAX);
        assert_eq!(c.push("rest of it\nnext\n"), "next\n");
    }
}
