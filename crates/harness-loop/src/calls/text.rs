// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Calls written as reply text (`docs/tools.md`): taken out of a reply
//! step's text before the reply is recorded, so the person never sees
//! them, and added to the step's calls. One that names an offered tool
//! with a valid input is made; any other is answered with what went
//! wrong. Each result's `meta.repaired` is `text`. While the reply
//! streams, only text every reading of the finished reply keeps is shown,
//! so the live text is the start of the recorded text; the rest of it is
//! sent when the reply ends.

use super::{record, Notes, Prepared};
use crate::machine::{Session, Step};
use crate::*;
use harness_core::kits::runtime::tool_errors;
use harness_tools::repair::REPAIRED as TEXT;
use harness_tools::{text_calls, without_calls, InputText, LiveText, ToolDone};
use std::ops::Range;

/// Added to the answer to a call written as text that did not run.
const AS_CALL: &str = "Make tool calls as calls, never as reply text.";

impl Session {
    /// Take the calls a reply step that was not refused wrote as text out
    /// of its text blocks, and the stream with them, and add them to its
    /// calls. A block left with only white space is dropped. What the
    /// live channel held back of what is kept is sent now.
    pub(crate) fn take_text_calls(&mut self, step: &mut Step) {
        let names: Vec<String> = (self.offered_tools().into_iter()).map(|t| t.name).collect();
        let mut gone = Vec::new();
        for (b, block) in step.blocks.iter_mut().enumerate() {
            let Block::Text { text } = block else {
                continue;
            };
            let found = match step.refusal {
                None => text_calls(text, &names),
                Some(_) => Vec::new(),
            };
            let spans: Vec<Range<usize>> = found.iter().map(|c| c.span.clone()).collect();
            if !found.is_empty() {
                shrink(&mut step.stream, b, &spans);
                *text = without_calls(text, &found);
            }
            let live = step.live.get(b).cloned().unwrap_or_default();
            // A refused reply keeps its text as written, past calls shown around.
            let rest = match step.refusal.is_some() && live.passed() > 0 {
                true => "",
                false => live.rest(text),
            };
            if !rest.is_empty() {
                let rest = rest.to_string();
                self.live_delta(&step.id, b, rest);
            }
            if !found.is_empty() && text.trim().is_empty() {
                gone.push(b);
            }
            for c in found {
                step.texted.push((!c.read).then_some(c.quote));
                step.calls.push((c.tool, c.input));
            }
        }
        drop_blocks(step, &gone);
    }

    /// Text of block `block` of `step` on the live channel.
    fn live_delta(&mut self, step: &StepId, block: usize, text: String) {
        let Some(turn) = self.turn.as_ref().map(|t| t.id.clone()) else {
            return;
        };
        self.out.push(Output::Delta(LiveDelta {
            session: self.id.clone(),
            turn,
            step: step.clone(),
            after_seq: self.seq,
            block: block as u32,
            kind: DeltaKind::Text,
            text,
            call: None,
            tool: None,
        }));
    }

    /// A call the step wrote as text, made ready. `unread` quotes one
    /// whose name or input could not be read.
    pub(crate) fn prepare_written(
        &self,
        id: CallId,
        tool: &str,
        raw: &str,
        unread: Option<&str>,
        reply_cut: bool,
    ) -> Prepared {
        let mut p = match unread {
            Some(quote) => Prepared::Answered {
                logged: record(&id, tool, None, &InputText::Cut, raw),
                done: ToolDone::error(
                    tool_errors::INPUT,
                    &format!("A tool call written as reply text could not be read: {quote}"),
                ),
                valid: false,
                notes: Notes::default(),
            },
            None => self.prepare(id, tool, raw, reply_cut),
        };
        match &mut p {
            Prepared::Run { notes, .. } => notes.repaired = Some(TEXT),
            Prepared::Answered { done, notes, .. } => {
                notes.repaired = Some(TEXT);
                let failed = done
                    .error
                    .clone()
                    .filter(|_| done.outcome == ToolOutcome::Error);
                if let Some(err) = failed {
                    *done = ToolDone::error(&err.code, &format!("{} {AS_CALL}", err.message));
                }
            }
        }
        p
    }
}

/// The text of a reply step's block `block` that may be shown live now,
/// past what was shown before, if any.
pub(crate) fn live(step: &mut Step, block: usize) -> Option<String> {
    let Some(Block::Text { text }) = step.blocks.get(block) else {
        return None;
    };
    if step.live.len() <= block {
        step.live.resize_with(block + 1, LiveText::default);
    }
    let shown = step.live[block].next(text);
    (!shown.is_empty()).then_some(shown)
}

/// Each chunk of `block` made shorter by the bytes of `spans` it held;
/// chunks left empty are dropped.
fn shrink(stream: &mut Vec<Chunk>, block: usize, spans: &[Range<usize>]) {
    let mut at = 0usize;
    for Chunk(b, len, _) in stream.iter_mut() {
        if *b as usize != block {
            continue;
        }
        let range = at..at + *len as usize;
        at = range.end;
        let cut: usize = (spans.iter())
            .map(|s| {
                s.end
                    .min(range.end)
                    .saturating_sub(s.start.max(range.start))
            })
            .sum();
        *len -= cut as u32;
    }
    stream.retain(|c| c.0 as usize != block || c.1 > 0);
}

/// `gone` blocks dropped, with their chunks; later chunks renumbered.
fn drop_blocks(step: &mut Step, gone: &[usize]) {
    if gone.is_empty() {
        return;
    }
    step.stream.retain(|c| !gone.contains(&(c.0 as usize)));
    for c in step.stream.iter_mut() {
        c.0 -= gone.iter().filter(|g| **g < c.0 as usize).count() as u32;
    }
    for b in gone.iter().rev() {
        step.blocks.remove(*b);
    }
}
