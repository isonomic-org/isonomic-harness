// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Repeated calls: a turn's record of finished calls, each kept as the
//! signature of its call and the digest of its result. Equal calls with
//! equal results in one step count once: the model had not read the first
//! result when it made the second. When the newest
//! entries repeat a cycle of one, two or three calls, the third repetition
//! earns the result a note and the fifth ends the turn.

use harness_core::runtime::{errors, REPEAT_NOTE};
use harness_core::*;
use std::collections::BTreeMap;

/// How many calls a record keeps, newest last.
const KEPT: usize = 32;

/// FNV-1a 64 of `bytes`, as `harness_core::future::fnv1a64` gives it
/// in hex.
pub(crate) fn hash(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// The signature of a call: FNV-1a 64 of the tool name, a zero byte, and
/// the input's canonical JSON (keys sorted, no white space).
pub fn signature(tool: &str, input: &Value) -> u64 {
    let mut bytes = tool.as_bytes().to_vec();
    bytes.push(0);
    bytes.extend(serde_json::to_vec(input).unwrap_or_default());
    hash(&bytes)
}

/// The signature of a recorded call: of its raw input when the input was
/// not JSON.
pub fn call_signature(call: &ToolCall) -> u64 {
    match &call.input_raw {
        Some(raw) => signature(&call.tool, &Value::from(raw.as_str())),
        None => signature(&call.tool, &call.input),
    }
}

/// FNV-1a 64 of a result's blocks joined by a newline: a text block's
/// text, any other block as JSON after a zero byte.
pub fn result_digest(content: &[Block]) -> u64 {
    let parts: Vec<String> = (content.iter())
        .map(|b| match b {
            Block::Text { text } => text.clone(),
            other => format!("\0{}", serde_json::to_string(other).unwrap_or_default()),
        })
        .collect();
    hash(parts.join("\n").as_bytes())
}

/// What the record says about the call just finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    /// Nothing to do.
    None,
    /// Third repetition: add `REPEAT_NOTE` to this result.
    Note,
    /// Fifth repetition: end the turn.
    Stop,
}

/// The finished calls of a turn, newest last, at most 32 kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    calls: Vec<(u64, u64)>,
    /// What the running step added.
    step: Vec<(u64, u64)>,
}

impl Record {
    /// A new step starts: its calls are made knowing the results so far.
    pub fn next_step(&mut self) {
        self.step.clear();
    }

    /// Whether a call of `signature` should not run: the last four entries
    /// are that call, each with one same result.
    pub fn refuses(&self, signature: u64) -> bool {
        let n = self.calls.len();
        n >= 4
            && self.calls[n - 4..]
                .iter()
                .all(|c| *c == (signature, self.calls[n - 1].1))
    }

    /// Adds a finished call and judges it: for a cycle of 1, 2 or 3 calls
    /// (of 2 or 3 not all equal), the count is how many complete copies of
    /// it end the record; the largest count decides.
    pub fn push(&mut self, signature: u64, digest: u64) -> Repeat {
        let entry = (signature, digest);
        if self.step.contains(&entry) {
            return Repeat::None;
        }
        self.step.push(entry);
        self.calls.push(entry);
        if self.calls.len() > KEPT {
            self.calls.remove(0);
        }
        let n = self.calls.len();
        let mut count = 0;
        for len in 1..=3.min(n) {
            let tail = &self.calls[n - len..];
            if len > 1 && tail.iter().all(|c| *c == tail[0]) {
                continue;
            }
            let mut k = 1;
            while (k + 1) * len <= n && self.calls[n - (k + 1) * len..n - k * len] == *tail {
                k += 1;
            }
            count = count.max(k);
        }
        match count {
            3 => Repeat::Note,
            c if c >= 5 => Repeat::Stop,
            _ => Repeat::None,
        }
    }

    /// The record of turn `turn` in `events`: every result of its calls in
    /// log order, the note taken off. The results of calls that were not
    /// run because their reply was cut or could call no tool do not count.
    pub fn from_log(events: &[SessionEvent], turn: &TurnId) -> Self {
        Self::from_log_by(events, turn, call_signature)
    }

    /// [`from_log`](Self::from_log), with each logged call signed by `sign`:
    /// the loop signs the call that ran, found and coerced.
    pub fn from_log_by(
        events: &[SessionEvent],
        turn: &TurnId,
        sign: impl Fn(&ToolCall) -> u64,
    ) -> Self {
        let mut record = Record::default();
        let mut calls: BTreeMap<&CallId, u64> = BTreeMap::new();
        for e in events.iter().filter(|e| e.turn.as_ref() == Some(turn)) {
            match &e.event {
                Event::StepStart(_) => record.next_step(),
                Event::ToolCall(c) => {
                    calls.insert(&c.call, sign(c));
                }
                Event::ToolResult(r) if counts(r) => {
                    if let Some(sig) = calls.get(&r.call) {
                        record.push(*sig, result_digest(&without_note(&r.content)));
                    }
                }
                _ => {}
            }
        }
        record
    }
}

/// Whether a result counts in the record.
pub(crate) fn counts(r: &ToolResult) -> bool {
    let code = r.error.as_ref().map(|e| e.code.as_str());
    !matches!(code, Some(errors::TOOL_CUT_OFF | errors::TOOL_NOT_NOW))
}

/// `content` with `REPEAT_NOTE` on its last text block.
pub(crate) fn with_note(mut content: Vec<Block>) -> Vec<Block> {
    let last = content.iter_mut().rev().find_map(|b| match b {
        Block::Text { text } => Some(text),
        _ => None,
    });
    match last {
        Some(text) => {
            text.push('\n');
            text.push_str(REPEAT_NOTE);
        }
        None => content.push(Block::text(REPEAT_NOTE)),
    }
    content
}

/// `content` as it was before `with_note`.
fn without_note(content: &[Block]) -> Vec<Block> {
    let mut content = content.to_vec();
    let at = content
        .iter()
        .rposition(|b| matches!(b, Block::Text { .. }));
    if let Some(Block::Text { text }) = at.map(|i| &mut content[i]) {
        let tail = format!("\n{REPEAT_NOTE}");
        if let Some(head) = text.strip_suffix(&tail) {
            *text = head.to_owned();
        } else if text == REPEAT_NOTE {
            content.remove(at.unwrap_or_default());
        }
    }
    content
}

#[cfg(test)]
mod tests {
    #[test]
    fn hash_is_the_shared_digest() {
        let text = b"read_file\0{}";
        let hex = harness_core::future::fnv1a64(text);
        assert_eq!(format!("{:016x}", super::hash(text)), hex);
    }
}
