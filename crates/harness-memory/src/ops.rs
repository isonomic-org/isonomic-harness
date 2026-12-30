// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A write and a forget as the memory tools and the person's own calls
//! make them: the text as one line, the shelf's limits, duplicates folded
//! away, and a full shelf answered with the least used entries. Nothing is
//! ever deleted to make room.

use crate::find::id_order;
use crate::*;
use harness_core::kits::memory::memory_errors as codes;
use harness_core::text::{fold, utc_day};
use harness_core::{MemoryOp, MemoryScope};

/// One line of text: each run of line breaks and tabs as one space, ends
/// trimmed.
pub fn one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    for c in text.chars() {
        if matches!(c, '\n' | '\r' | '\t') {
            gap = true;
            continue;
        }
        if gap {
            out.push(' ');
            gap = false;
        }
        out.push(c);
    }
    out.trim().to_owned()
}

/// The shelf a place belongs to: the user's, one app's (all its
/// containers), or one agent's.
pub fn shelf(place: &Place) -> Place {
    Place {
        container: None,
        ..place.clone()
    }
}

/// A shelf's limits: entries and bytes of text.
pub fn limits(scope: &MemoryScope) -> (usize, usize) {
    match scope {
        MemoryScope::Agent => (NOTES_MAX, NOTES_BYTES_MAX),
        _ => (ENTRIES_MAX, BYTES_MAX),
    }
}

/// The scope's word in results: `user`, `app` or `agent`.
pub fn scope_word(scope: &MemoryScope) -> &'static str {
    match scope {
        MemoryScope::User => "user",
        MemoryScope::Agent => "agent",
        _ => "app",
    }
}

/// What a write did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrote {
    /// A new entry: it, how many the shelf keeps now, and its limit.
    Saved {
        /// The entry.
        memory: Memory,
        /// Entries on the shelf after the write.
        kept: usize,
        /// The shelf's entry limit.
        limit: usize,
    },
    /// The next revision of the entry `replaces` named.
    Revised(Memory),
    /// The folded text equals a kept entry's: nothing was written.
    Already(MemoryId),
}

/// A refusal: its code, its text, and for a full shelf the entries it
/// lists, each a line's start and the entry's reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// One of `harness_core::kits::memory::memory_errors`.
    pub code: &'static str,
    /// The result text; never a memory's text.
    pub text: String,
    /// For `memory.full`: the least used entries.
    pub listed: Vec<(String, MemoryRef)>,
}

impl Refused {
    /// A refusal with no listing.
    pub fn new(code: &'static str, text: impl Into<String>) -> Self {
        Self {
            code,
            text: text.into(),
            listed: Vec::new(),
        }
    }
}

/// The text check: one line of 1 to [`TEXT_MAX`] bytes.
pub fn check_line(text: &str) -> Result<(), Refused> {
    if text.is_empty() || text.len() > TEXT_MAX {
        let msg = format!(
            "Not saved: text is one line of 1 to {TEXT_MAX} bytes; this is {}.",
            text.len()
        );
        return Err(Refused::new(codes::INVALID, msg));
    }
    Ok(())
}

fn number(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `memory.full`, listing the five least used entries (lowest id first
/// on a tie).
fn full(first: String, entries: &[Memory]) -> Refused {
    let mut by_use: Vec<&Memory> = entries.iter().collect();
    by_use.sort_by_key(|m| (m.used, id_order(&m.reference.id)));
    let listed = by_use
        .into_iter()
        .take(5)
        .map(|m| {
            let line = format!("{} | {} | ", m.reference.id, utc_day(m.at));
            (line, m.reference())
        })
        .collect();
    Refused {
        code: codes::FULL,
        text: format!("{first}\nRevise one with replaces, or forget one. Least used:"),
        listed,
    }
}

/// Check the text, fold duplicates, keep the shelf's limits, then create
/// the entry or revise `write.replaces`. A store failure is
/// `memory.try_later`.
pub async fn write(store: &dyn MemoryStore, w: &Write) -> Result<Wrote, Refused> {
    check_line(&w.text)?;
    let scope = &w.place.scope;
    let word = scope_word(scope);
    let entries = store.list(&shelf(&w.place)).await;
    let old = match &w.replaces {
        Some(id) => match entries.iter().find(|m| &m.reference.id == id) {
            Some(m) => Some(m),
            None => {
                let msg = format!("No memory {id} in {word} memory.");
                return Err(Refused::new(codes::NOT_FOUND, msg));
            }
        },
        None => None,
    };
    let text = fold(&w.text);
    if let Some(same) = entries.iter().find(|m| fold(&m.text) == text) {
        return Ok(Wrote::Already(same.reference.id.clone()));
    }
    let (max, max_bytes) = limits(scope);
    let bytes: usize = entries.iter().map(|m| m.text.len()).sum();
    let after = bytes - old.map_or(0, |m| m.text.len()) + w.text.len();
    if old.is_none() && entries.len() + 1 > max {
        let first = format!(
            "Not saved: {word} memory is full ({} of {} entries).",
            entries.len(),
            max
        );
        return Err(full(first, &entries));
    }
    if after > max_bytes {
        let first = format!(
            "Not saved: {word} memory is full ({} of {} bytes; this needs {}).",
            number(bytes),
            number(max_bytes),
            w.text.len()
        );
        return Err(full(first, &entries));
    }
    match store.save(w.clone()).await {
        Ok(saved) if saved.op == MemoryOp::Created => Ok(Wrote::Saved {
            memory: saved.memory,
            kept: entries.len() + 1,
            limit: max,
        }),
        Ok(saved) => Ok(Wrote::Revised(saved.memory)),
        Err(e) if e.code == errors::BACKEND => Err(Refused::new(
            codes::TRY_LATER,
            "Not saved: memory is busy. Go on without saving.",
        )),
        Err(e) => Err(Refused::new(codes::INVALID, e.message)),
    }
}

/// Delete one memory found on the first of `shelves` that holds it, and
/// give its current reference and scope.
pub async fn forget(
    store: &dyn MemoryStore,
    shelves: &[Place],
    id: &MemoryId,
) -> Result<(MemoryRef, MemoryScope), Refused> {
    let not_found = || Refused::new(codes::NOT_FOUND, format!("No memory {id} here."));
    for place in shelves {
        if store.find(place, id).await.is_some() {
            return match store.delete(id).await {
                Ok(r) => Ok((r, place.scope.clone())),
                Err(e) if e.code == errors::NOT_FOUND => Err(not_found()),
                Err(_) => Err(Refused::new(
                    codes::TRY_LATER,
                    "Not forgotten: memory is busy. Try once more later.",
                )),
            };
        }
    }
    Err(not_found())
}
