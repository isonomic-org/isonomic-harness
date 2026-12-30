// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory block a session's context carries: built once, when the
//! session is created, from the person's entries (the user's and the
//! app's shelves) and the agent's notes, within the hardware profile's
//! budget.
//!
//! Tainted notes are left out. Entries and notes go pinned first, then
//! most recently used, then newest id. The notes take the longest prefix
//! whose part fits a quarter of the budget; the entries the longest
//! prefix for which the whole block fits. An entry is in or out, never
//! cut, and a line names how many entries were left out.

#[path = "block/legacy.rs"]
mod legacy;

pub use legacy::refs;
#[allow(deprecated)]
pub use legacy::{cost, line_tokens, place, rank, Budget, AGE_BYTES, FRAME_TOKENS};

use crate::find::id_order;
use crate::Memory;
use harness_core::memory::{block_text, MemoryBlock, MemoryLayout};
use harness_core::Profile;
use std::cmp::Reverse;

/// The block's token budget: 300 on the Intel and Low profiles (and an
/// unknown one), 1,500 on Standard, 3,000 on High.
pub fn budget(profile: Option<&Profile>) -> u64 {
    match profile {
        Some(Profile::Standard) => 1_500,
        Some(Profile::High) => 3_000,
        _ => 300,
    }
}

/// `memories` in block order: pinned first, then most recently used,
/// then highest id.
pub fn order(memories: &mut [Memory]) {
    memories.sort_by_key(|m| {
        (
            Reverse(m.pinned),
            Reverse(m.used),
            Reverse(id_order(&m.reference.id)),
        )
    });
}

fn texts(m: &[Memory]) -> Vec<&str> {
    m.iter().map(|m| m.text.as_str()).collect()
}

/// Choose what fits `budget` tokens as `est` counts them. `entries` are
/// the user and app shelves together, `notes` the agent shelf. `search`
/// says whether the "more" line may name `memory_search`.
pub fn build(
    entries: &[Memory],
    notes: &[Memory],
    budget: u64,
    search: bool,
    est: &dyn Fn(&str) -> u64,
) -> MemoryBlock {
    let clean = |m: &[Memory]| {
        let mut v: Vec<Memory> = m.iter().filter(|m| !m.tainted).cloned().collect();
        order(&mut v);
        v
    };
    let (entries, notes) = (clean(entries), clean(notes));
    let layout = |e: usize, n: usize| MemoryLayout {
        entries: e as u32,
        more: (entries.len() - e) as u32,
        notes: n as u32,
        bytes: 0,
    };
    let mut n = 0;
    while n < notes.len() {
        let part = block_text(&layout(0, n + 1), &texts(&notes[..n + 1]), search);
        if est(&part) > budget / 4 {
            break;
        }
        n += 1;
    }
    let shown = |e: usize| {
        let mut all = texts(&entries[..e]);
        all.extend(texts(&notes[..n]));
        block_text(&layout(e, n), &all, search)
    };
    let mut e = 0;
    while e < entries.len() && est(&shown(e + 1)) <= budget {
        e += 1;
    }
    let mut placed = layout(e, n);
    placed.bytes = shown(e).len() as u32;
    let refs = entries[..e]
        .iter()
        .chain(&notes[..n])
        .map(Memory::reference)
        .collect();
    MemoryBlock {
        refs,
        layout: placed,
    }
}

/// The block as text, given each reference's text in order.
pub fn text(layout: &MemoryLayout, shown: &[&str], search: bool) -> String {
    block_text(layout, shown, search)
}
