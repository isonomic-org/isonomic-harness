// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory block of a context record, by reference, and filling it
//! when a request is sent (rules MEM-07.3 to MEM-07.7, MEM-04.3 to 4.5,
//! MEM-08.5).
//!
//! A record with a `memory_layout` stands for its text, then the block:
//! the entries' heading and one `- ` line per entry, the notes' heading
//! and lines, and the "more" line, each line's text a reference part.
//! The log never holds a memory's text; [`fill`] puts each reference's
//! text, or `[memory deleted]`, or `[memory withheld]`, in its line.

use crate::model::{ModelRequest, Part};
use crate::recall::{memory_refs, resolve_memory, RefText, RefTexts};
use harness_core::memory::{more_line, MemoryLayout, Resolved, BLOCK_HEADING, NOTES_HEADING};
use harness_core::{MemoryRef, PrivacyTag, System};

/// The parts the block of `layout` stands for, around its references.
fn block(layout: &MemoryLayout, refs: &[MemoryRef]) -> Vec<Part> {
    let entries = (layout.entries as usize).min(refs.len());
    let notes = (layout.notes as usize).min(refs.len() - entries);
    let mut out: Vec<Part> = Vec::new();
    let mut text = String::new();
    let lines = |out: &mut Vec<Part>, text: &mut String, heading: &str, refs: &[MemoryRef]| {
        if refs.is_empty() {
            return;
        }
        text.push_str(heading);
        text.push('\n');
        for r in refs {
            text.push_str("- ");
            out.push(Part::Text {
                text: std::mem::take(text),
            });
            out.push(Part::MemoryRef {
                id: r.id.clone(),
                revision: r.revision,
                hash: r.hash.clone(),
            });
            text.push('\n');
        }
    };
    lines(&mut out, &mut text, BLOCK_HEADING, &refs[..entries]);
    lines(
        &mut out,
        &mut text,
        NOTES_HEADING,
        &refs[entries..entries + notes],
    );
    if layout.more > 0 && !out.is_empty() {
        text.push_str(&more_line(layout.more, true));
        text.push('\n');
    }
    if !text.is_empty() {
        out.push(Part::Text { text });
    }
    out
}

/// The parts a context record stands for: its text, then, when it has
/// references laid out as a block, the block with one reference part per
/// entry. A record without a layout gives its references as a run (the
/// framed block of earlier logs).
pub fn block_parts(system: &System) -> Vec<Part> {
    let mut out = Vec::new();
    if !system.text.is_empty() {
        out.push(Part::Context {
            text: system.text.clone(),
        });
    }
    match &system.memory_layout {
        Some(layout) if !system.memory.is_empty() => out.extend(block(layout, &system.memory)),
        _ => out.extend(system.memory.iter().map(|m| Part::MemoryRef {
            id: m.id.clone(),
            revision: m.revision,
            hash: m.hash.clone(),
        })),
    }
    out
}

/// Every memory reference of a request, each once, in order.
pub fn refs(request: &ModelRequest) -> Vec<MemoryRef> {
    memory_refs(request)
}

/// What filling did, counted per reference of [`refs`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filled {
    /// References that showed their text.
    pub shown: u32,
    /// References shown as `[memory deleted]`: the redactions.
    pub deleted: u32,
    /// References shown as `[memory withheld]`.
    pub withheld: u32,
}

/// Replace each reference part by `resolved[i].shown()`, in the order of
/// [`refs`], and set the `contains_memory` tag exactly when a text was
/// shown. A reference with no answer is withheld.
pub fn fill(request: &mut ModelRequest, resolved: &[Resolved]) -> Filled {
    let all = refs(request);
    let mut filled = Filled::default();
    let mut texts = RefTexts::new();
    for (i, r) in all.iter().enumerate() {
        let answer = resolved.get(i).unwrap_or(&Resolved::Withheld);
        let text = match answer {
            Resolved::Text(t) => {
                filled.shown += 1;
                RefText::Text(t.clone())
            }
            Resolved::Deleted => {
                filled.deleted += 1;
                RefText::Deleted
            }
            Resolved::Withheld => {
                filled.withheld += 1;
                RefText::Text(answer.shown().to_owned())
            }
        };
        texts.insert(r, text);
    }
    // Every reference has an answer, so filling cannot fail.
    let _ = resolve_memory(request, &texts);
    request.privacy.retain(|t| *t != PrivacyTag::ContainsMemory);
    if filled.shown > 0 {
        request.privacy.push(PrivacyTag::ContainsMemory);
    }
    filled
}

/// The references of the block the log last placed, when no summary
/// compaction came after it: what the session's model still reads. A
/// context record with references and a layout is a block; a record
/// that used memory without one means the block was empty (MEM-07.5).
pub fn placed(events: &[harness_core::SessionEvent]) -> Option<Vec<MemoryRef>> {
    use harness_core::{Event, MemoryPolicy, SystemOrigin};
    let mut used = false;
    for e in events.iter().rev() {
        match &e.event {
            Event::Compacted(c) if c.summary.is_some() => break,
            Event::System(s) if s.origin == SystemOrigin::Context => {
                if s.memory_layout.is_some() && !s.memory.is_empty() {
                    return Some(s.memory.clone());
                }
                used |= s.memory_policy == Some(MemoryPolicy::Used);
            }
            _ => {}
        }
    }
    used.then(Vec::new)
}
