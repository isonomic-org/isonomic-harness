// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The block as it was chosen before the plan's block (kinds first, a
//! frame of fixed cost, lines with their age). Superseded by
//! [`super::build`]; kept, deprecated, so callers still build.

#![allow(deprecated)]

use crate::{Memory, MemoryKind};
use harness_core::{MemoryRef, Profile};

/// What a profile allows memory: the block's size and the most search
/// results.
#[deprecated(note = "use block::budget (tokens) and SEARCH_LIMIT")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// The block's largest size, in tokens.
    pub tokens: u64,
    /// The most results one search gives.
    pub search: usize,
}

impl Budget {
    /// The budget of a hardware profile: [`super::budget`] tokens, and
    /// [`crate::SEARCH_LIMIT`] results.
    pub fn of(profile: Option<&Profile>) -> Self {
        Self {
            tokens: super::budget(profile),
            search: crate::SEARCH_LIMIT,
        }
    }
}

/// The room a line keeps for its age, `(saved 999 days ago) `.
#[deprecated(note = "the block's lines carry no age")]
pub const AGE_BYTES: usize = 21;

/// What the old block's frame cost, in tokens.
#[deprecated(note = "use block::build, which counts the whole text")]
pub const FRAME_TOKENS: u64 = 32;

/// What one memory's line cost in the old block, in tokens.
#[deprecated(note = "use block::build, which counts the whole text")]
pub fn line_tokens(m: &Memory) -> u64 {
    let bytes = m.reference.id.as_str().len() + m.text.len() + 4 + AGE_BYTES;
    (bytes as u64).div_ceil(4)
}

fn kind_rank(k: MemoryKind) -> usize {
    MemoryKind::ALL
        .iter()
        .position(|x| *x == k)
        .unwrap_or(usize::MAX)
}

/// `memories` in the old block order: pinned, kind, most used, newest.
#[deprecated(note = "use block::order")]
pub fn rank(memories: &mut [Memory]) {
    memories.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then(kind_rank(a.kind).cmp(&kind_rank(b.kind)))
            .then(b.uses.cmp(&a.uses))
            .then(b.at.cmp(&a.at))
            .then(b.reference.id.cmp(&a.reference.id))
    });
}

/// The memories the old block carried, in order, within `tokens`.
#[deprecated(note = "use block::build")]
pub fn place(mut memories: Vec<Memory>, tokens: u64) -> Vec<Memory> {
    rank(&mut memories);
    let Some(mut left) = tokens.checked_sub(FRAME_TOKENS) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for m in memories {
        let cost = line_tokens(&m);
        if cost <= left {
            left -= cost;
            out.push(m);
        }
    }
    out
}

/// What the old block cost in tokens; nothing when it is empty.
#[deprecated(note = "use block::build, whose layout records the bytes")]
pub fn cost(placed: &[Memory]) -> u64 {
    if placed.is_empty() {
        return 0;
    }
    FRAME_TOKENS + placed.iter().map(line_tokens).sum::<u64>()
}

/// The references of placed memories, in order.
pub fn refs(placed: &[Memory]) -> Vec<MemoryRef> {
    placed.iter().map(Memory::reference).collect()
}
