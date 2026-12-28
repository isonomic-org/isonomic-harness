// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The cut of a result over its limit: head and tail stay, with a marker
//! between that names the bytes left out.

use super::ToolDone;
use harness_core::*;

/// Apply an output limit to everything a result holds, measured block by
/// block. Text over `max_bytes` keeps its head and tail with a marker
/// between. A result with other blocks that is over the limit keeps the
/// ones that fit in half of it; each other one becomes a line of text
/// saying what was left out, and the text is cut to the room that
/// remains. Everything kept stays in the order the tool gave it: text
/// stands where it stood between the blocks that stay. The result
/// records what was cut.
pub fn limit_output(done: ToolDone, max_bytes: usize) -> ToolDone {
    limit_with(done, max_bytes, None)
}

/// [`limit_output`], for a result whose whole text was kept as `call`:
/// the marker names `result_read`.
pub fn limit_kept(done: ToolDone, max_bytes: usize, call: &CallId) -> ToolDone {
    limit_with(done, max_bytes, Some(call))
}

/// The text a store keeps for a result: its text blocks joined by a
/// newline. `None` when there is no text.
pub fn kept_text(done: &ToolDone) -> Option<String> {
    let texts: Vec<&str> = done
        .content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

/// The marker between head and tail.
fn marker(left_out: usize, kept: Option<&CallId>) -> String {
    match kept {
        None => format!("\n[cut: {left_out} bytes left out]\n"),
        Some(c) => {
            format!("\n[cut: {left_out} bytes left out; kept as call {c}; use result_read]\n")
        }
    }
}

fn limit_with(done: ToolDone, max_bytes: usize, kept: Option<&CallId>) -> ToolDone {
    let total: usize = done.content.iter().map(block_bytes).sum();
    let all_text = done.content.iter().all(|b| matches!(b, Block::Text { .. }));
    // Joined text has a line break between blocks.
    let joins = if all_text {
        done.content.len().saturating_sub(1)
    } else {
        0
    };
    if total + joins <= max_bytes {
        return done;
    }
    // The result in order: runs of text, and the blocks that stay.
    let mut parts: Vec<Result<String, Block>> = Vec::new();
    let mut room = max_bytes / 2;
    for b in &done.content {
        let size = block_bytes(b);
        let line = match b {
            Block::Text { text } => text.clone(),
            other if size <= room => {
                room -= size;
                parts.push(Err(other.clone()));
                continue;
            }
            other => format!(
                "[A {} block of {size} bytes was left out: the result was too large.]",
                block_name(other)
            ),
        };
        match parts.last_mut() {
            Some(Ok(text)) => {
                text.push('\n');
                text.push_str(&line);
            }
            _ => parts.push(Ok(line)),
        }
    }
    let room = max_bytes - (max_bytes / 2 - room);
    let mut texts: Vec<&mut String> = parts.iter_mut().filter_map(|p| p.as_mut().ok()).collect();
    let (head, tail) = cut(&mut texts, room, kept);
    let content = parts.into_iter().filter_map(|p| match p {
        Ok(text) if text.is_empty() => None,
        Ok(text) => Some(Block::text(text)),
        Err(block) => Some(block),
    });
    ToolDone {
        content: content.collect(),
        truncated: Some(Truncation {
            original_bytes: (total + joins) as u64,
            head_bytes: head as u64,
            tail_bytes: tail as u64,
        }),
        ..done
    }
}

/// Cut `texts`, read as one text, to `max` bytes: its head and tail stay,
/// each where it was, with a marker where the head ends. A text that
/// falls wholly between them is left empty. Returns how many bytes of
/// head and tail were kept; text that fits is kept whole.
fn cut(texts: &mut [&mut String], max: usize, kept: Option<&CallId>) -> (usize, usize) {
    let total: usize = texts.iter().map(|t| t.len()).sum();
    if total <= max {
        return (total, 0);
    }
    let head = max * 3 / 4;
    let tail_start = total - (max - head);
    // What is left out of each text, and of all of them.
    let mut gaps = Vec::new();
    let mut at = 0;
    for text in texts.iter() {
        let mut from = head.saturating_sub(at).min(text.len());
        while !text.is_char_boundary(from) {
            from -= 1;
        }
        let mut to = tail_start.saturating_sub(at).min(text.len());
        while !text.is_char_boundary(to) {
            to += 1;
        }
        gaps.push((from, to));
        at += text.len();
    }
    let omitted: usize = gaps.iter().map(|(from, to)| to - from).sum();
    let (mut kept_head, mut kept_tail, mut marked) = (0, 0, false);
    for (text, (from, to)) in texts.iter_mut().zip(gaps) {
        kept_head += from;
        kept_tail += text.len() - to;
        if from == text.len() {
            continue;
        }
        let marker = match marked {
            false => marker(omitted, kept),
            true => String::new(),
        };
        marked = true;
        text.replace_range(from..to, &marker);
    }
    (kept_head, kept_tail)
}

fn block_name(b: &Block) -> &str {
    match b {
        Block::Text { .. } => "text",
        Block::Reasoning { .. } => "reasoning",
        Block::Attachment(_) => "attachment",
        Block::Mention { .. } => "mention",
        Block::Json { .. } => "json",
        Block::MemoryRef(_) => "memory_ref",
        Block::Skill(_) => "skill",
        Block::Unknown(u) => &u.kind.0,
    }
}

/// About how many bytes a block takes: its text, or its data as JSON.
fn block_bytes(b: &Block) -> usize {
    match b {
        Block::Text { text } | Block::Reasoning { text, .. } => text.len(),
        Block::Attachment(a) => {
            a.name.len() + a.media_type.len() + a.text.as_ref().map_or(0, String::len)
        }
        Block::Mention { target, id, label } => target.len() + id.len() + label.len(),
        Block::Json { value } => value_bytes(value),
        Block::MemoryRef(m) => m.hash.len(),
        Block::Skill(s) => s.name.len() + s.text.len(),
        Block::Unknown(u) => u
            .fields
            .iter()
            .map(|(k, v)| k.len() + 4 + value_bytes(v))
            .sum(),
    }
}

/// About how many bytes a value takes as JSON, without writing it out.
fn value_bytes(v: &Value) -> usize {
    match v {
        Value::Null | Value::Bool(_) => 5,
        Value::Number(_) => 8,
        Value::String(s) => s.len() + 2,
        Value::Array(items) => 2 + items.iter().map(|i| value_bytes(i) + 1).sum::<usize>(),
        Value::Object(map) => {
            let fields = map.iter().map(|(k, v)| k.len() + 4 + value_bytes(v));
            2 + fields.sum::<usize>()
        }
    }
}
