// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What of a reply's text may be shown while it streams: only what every
//! reading of the finished text keeps as reply text, so what is shown is
//! always the start of what is recorded. Nothing shows while the reply
//! could still be one call object; text stops before a call or a tag that
//! could open one and goes on after a call that ended; white space at the
//! end waits for what follows it, since a call that ends the reply takes
//! the white space before it.

use super::scan::Scan;
use harness_core::{extend_reply, Block};

/// The keys of a reply that is one call object.
const KEYS: [&str; 3] = ["name", "arguments", "parameters"];

/// The live text of one block of a reply.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveText {
    scan: Scan,
    object: Object,
    /// Bytes of the block looked at for the object.
    looked: usize,
    /// Bytes of the block the live text was taken from.
    at: usize,
    /// White space taken but not shown: what follows it decides.
    held: String,
    /// Calls the shown text went past.
    passed: usize,
    /// Bytes shown.
    sent: usize,
}

/// The live channel of a whole reply: the live text of each text block,
/// and the reply as shown so far, its text as [`LiveText`] lets it show
/// and its reasoning as streamed. What a reply saves while it streams is
/// what was shown, so a save never holds what the live text holds back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveReply {
    blocks: Vec<LiveText>,
    shown: Vec<Block>,
}

impl LiveReply {
    /// The text to show now of text block `block`, whose text so far is
    /// `text`, past what was shown before; empty when nothing may show.
    pub fn text(&mut self, block: usize, text: &str) -> String {
        if self.blocks.len() <= block {
            self.blocks.resize_with(block + 1, LiveText::default);
        }
        let shown = self.blocks[block].next(text);
        if !shown.is_empty() {
            extend_reply(&mut self.shown, &[Block::text(shown.clone())]);
        }
        shown
    }

    /// Reasoning streamed, which shows as it comes.
    pub fn reasoning(&mut self, text: &str) {
        let block = Block::Reasoning {
            text: text.to_owned(),
            elapsed_ms: None,
        };
        extend_reply(&mut self.shown, &[block]);
    }

    /// The live text of text block `block`.
    pub fn block(&self, block: usize) -> LiveText {
        self.blocks.get(block).cloned().unwrap_or_default()
    }

    /// The reply as shown so far.
    pub fn shown(&self) -> &[Block] {
        &self.shown
    }
}

/// How far the start of a reply is from being one call object: fenced or
/// not, keys in any order.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Object {
    /// Only white space so far.
    #[default]
    Lead,
    /// This many backticks opening a fence.
    Ticks(u8),
    /// The fence's language.
    Lang,
    /// After the fence's line.
    Body,
    /// After `{`.
    Brace,
    /// In the first key, which starts here.
    Key(usize),
    /// It could be one until the reply ends.
    Could,
    /// It is not one.
    Not,
}

impl LiveText {
    /// The text to show now of `text`, the block so far, past what was
    /// shown before.
    pub fn next(&mut self, text: &str) -> String {
        self.scan.read(text, false);
        self.look(text);
        if self.object != Object::Not {
            return String::new();
        }
        let mut out = String::new();
        while let Some(span) = self.scan.calls.get(self.passed).map(|c| c.span.clone()) {
            self.take(&text[self.at..span.start], &mut out);
            self.at = span.end;
            self.passed += 1;
        }
        let sure = self.scan.sure(text.len()).max(self.at);
        self.take(&text[self.at..sure], &mut out);
        self.at = sure;
        self.sent += out.len();
        out
    }

    /// `piece`, reply text, shown up to its trailing white space, which
    /// is held with what was held before.
    fn take(&mut self, piece: &str, out: &mut String) {
        let kept = piece.trim_end();
        if !kept.is_empty() {
            out.push_str(&self.held);
            out.push_str(kept);
            self.held.clear();
        }
        self.held.push_str(&piece[kept.len()..]);
    }

    /// The rest of `recorded`, the block as recorded, past what was shown;
    /// empty when the shown text is not its start.
    pub fn rest<'a>(&self, recorded: &'a str) -> &'a str {
        recorded.get(self.sent..).unwrap_or_default()
    }

    /// Calls the shown text went past.
    pub fn passed(&self) -> usize {
        self.passed
    }

    /// The object check, on the bytes not yet looked at.
    fn look(&mut self, text: &str) {
        use Object::*;
        let b = text.as_bytes();
        while self.looked < b.len() && !matches!(self.object, Could | Not) {
            let (at, c) = (self.looked, b[self.looked]);
            let lang = |c: u8| c.is_ascii_alphanumeric() || c == b' ' || c == b'\t' || c == b'\r';
            self.object = match (self.object, c) {
                (Lead | Body | Brace, c) if c.is_ascii_whitespace() => self.object,
                (Lead, b'`') => Ticks(1),
                (Ticks(n), b'`') if n < 3 => Ticks(n + 1),
                (Ticks(3) | Lang, b'\n') => Body,
                (Ticks(3) | Lang, c) if lang(c) => Lang,
                (Lead | Body, b'{') => Brace,
                (Brace, b'"') => Key(at + 1),
                (Key(start), b'"') if KEYS.contains(&&text[start..at]) => Could,
                (Key(_), b'"') => Not,
                (Key(_), b'\\') => Could,
                (Key(start), _) => Key(start),
                _ => Not,
            };
            self.looked += 1;
        }
    }
}
