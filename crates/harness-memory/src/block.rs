// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory block a turn's context carries: which memories, in which
//! order, within the hardware profile's budget.
//!
//! Pinned memories come first, then instructions, preferences, facts and
//! notes; within each, the most used, then the newest. Each memory costs
//! its line (its id and its text) at four bytes a token, and the block
//! its frame; a memory that does not fit is passed over for a shorter one
//! after it.

use crate::{Memory, MemoryKind};
use harness_core::{MemoryRef, Profile};

/// What a profile allows memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// The block's largest size, in tokens.
    pub tokens: u64,
    /// The most results one search gives.
    pub search: usize,
}

/// The budget of a hardware profile: 600 tokens and 5 results on the
/// Intel and Low profiles (and an unknown one), 1,500 and 10 on Standard,
/// 3,000 and 10 on High.
pub fn budget(profile: Option<&Profile>) -> Budget {
    let (tokens, search) = match profile {
        Some(Profile::Standard) => (1_500, 10),
        Some(Profile::High) => (3_000, 10),
        _ => (600, 5),
    };
    Budget { tokens, search }
}

/// The room a line keeps for its age, `(saved 999 days ago) `.
pub const AGE_BYTES: usize = 21;

/// What the block's frame costs, in tokens: its opening, its note and its
/// closing line.
pub const FRAME_TOKENS: u64 = 32;

/// What one memory's line costs, in tokens.
pub fn line_tokens(m: &Memory) -> u64 {
    // "[id] (saved 999 days ago) text\n": room for the age it may carry.
    let bytes = m.reference.id.as_str().len() + m.text.len() + 4 + AGE_BYTES;
    (bytes as u64).div_ceil(4)
}

fn kind_rank(k: MemoryKind) -> usize {
    MemoryKind::ALL
        .iter()
        .position(|x| *x == k)
        .unwrap_or(usize::MAX)
}

/// `memories` in block order.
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

/// The memories the block carries, in order, within `tokens`. Nothing
/// when not even the frame fits.
pub fn place(mut memories: Vec<Memory>, tokens: u64) -> Vec<Memory> {
    rank(&mut memories);
    let mut left = match tokens.checked_sub(FRAME_TOKENS) {
        Some(left) => left,
        None => return Vec::new(),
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

/// What the block costs in tokens: its frame and its lines; nothing when
/// it is empty.
pub fn cost(placed: &[Memory]) -> u64 {
    if placed.is_empty() {
        return 0;
    }
    FRAME_TOKENS + placed.iter().map(line_tokens).sum::<u64>()
}

/// The references of placed memories, in order.
pub fn refs(placed: &[Memory]) -> Vec<MemoryRef> {
    placed.iter().map(|m| m.reference.clone()).collect()
}
