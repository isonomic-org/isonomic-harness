// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A write and a forget as the tools make them: the quote found in the
//! person's words, a full shelf answered with the least used entries,
//! duplicates folded away, the notes' own limit, and an unknown id.

use harness_core::kits::memory::memory_errors as codes;
use harness_core::*;
use harness_memory::contract::wait;
use harness_memory::evidence::{find_evidence, Said};
use harness_memory::ops::{forget, write, Wrote};
use harness_memory::*;

fn save(s: &FakeMemoryStore, place: &Place, text: &str) -> Memory {
    wait(s.save(Write::new(place.clone(), text, 0)))
        .unwrap()
        .memory
}

#[test]
fn quote_matches_after_case_and_space_folding() {
    let said = [Said {
        seq: 4,
        text: "I prefer metric units, always".into(),
    }];
    assert_eq!(find_evidence(&said, "i prefer  metric units"), Some(4));
    assert_eq!(find_evidence(&said, "I prefer imperial"), None);
    assert_eq!(find_evidence(&said, "metric"), None, "under eight bytes");
}

#[test]
fn sixty_fifth_entry_is_refused_with_five_candidates() {
    let s = FakeMemoryStore::new();
    let ids: Vec<MemoryId> = (1..=ENTRIES_MAX)
        .map(|n| save(&s, &Place::user(), &format!("Fact {n}.")).reference.id)
        .collect();
    // m_6 to m_64 were used later than m_1 to m_5.
    wait(s.touch(&ids[5..], 100));
    let refused = wait(Box::pin(write(
        &s,
        &Write::new(Place::user(), "One more fact.", 0),
    )))
    .unwrap_err();
    assert_eq!(refused.code, codes::FULL);
    let starts: Vec<&str> = refused.listed.iter().map(|(l, _)| l.as_str()).collect();
    for (n, line) in starts.iter().enumerate() {
        assert!(line.starts_with(&format!("m_{} | ", n + 1)), "{line}");
    }
    assert_eq!(starts.len(), 5);
    assert_eq!(s.len(), ENTRIES_MAX);
}

#[test]
fn duplicate_text_is_folded_and_not_stored() {
    let s = FakeMemoryStore::new();
    for n in 1..7 {
        save(&s, &Place::user(), &format!("Filler {n}."));
    }
    let kept = save(&s, &Place::user(), "Prefers metric units");
    assert_eq!(kept.reference.id, MemoryId::from("m_7"));
    let calls = s.calls();
    let w = Write::new(Place::user(), "  prefers  METRIC units ", 0);
    let got = wait(Box::pin(write(&s, &w))).unwrap();
    assert_eq!(got, Wrote::Already(MemoryId::from("m_7")));
    assert_eq!(s.len(), 7);
    // The shelf was listed; nothing was saved.
    assert_eq!(s.calls(), calls + 1);
}

#[test]
fn thirty_third_note_is_refused() {
    let s = FakeMemoryStore::new();
    let notes = Place::agent_of("a1", "p1");
    for n in 0..NOTES_MAX {
        save(&s, &notes, &format!("Note {n}."));
    }
    let w = Write::new(notes.clone(), "Tests live under tests/unit here", 0);
    let refused = wait(Box::pin(write(&s, &w))).unwrap_err();
    assert_eq!(refused.code, codes::FULL);
    assert_eq!(wait(s.list(&notes)).len(), NOTES_MAX);
}

#[test]
fn forget_unknown_id_is_not_found() {
    let s = FakeMemoryStore::new();
    let shelves = [Place::user(), Place::app("a1", None)];
    let refused = wait(Box::pin(forget(&s, &shelves, &MemoryId::from("m_9")))).unwrap_err();
    assert_eq!(refused.code, codes::NOT_FOUND);
    assert_eq!(refused.text, "No memory m_9 here.");
}

#[test]
fn forget_removes_every_revision() {
    let s = FakeMemoryStore::new();
    for n in 1..3 {
        save(&s, &Place::user(), &format!("Filler {n}."));
    }
    let first = save(&s, &Place::user(), "Lives in Porto.");
    let mut w = Write::new(Place::user(), "Lives in Lisbon.", 0);
    w.replaces = Some(first.reference.id.clone());
    let second = wait(s.save(w)).unwrap().memory;
    let id = MemoryId::from("m_3");
    let (gone, scope) = wait(Box::pin(forget(&s, &[Place::user()], &id))).unwrap();
    assert_eq!((gone.revision, scope), (2, MemoryScope::User));
    for r in [&first.reference, &second.reference] {
        assert_eq!(wait(s.resolve(r)), Ok(Resolved::Deleted));
    }
}

#[test]
fn a_busy_store_is_try_later() {
    let s = FakeMemoryStore::new();
    s.fail_next(MemoryError::new(errors::BACKEND, "locked"));
    let w = Write::new(Place::user(), "Prefers tea.", 0);
    let refused = wait(Box::pin(write(&s, &w))).unwrap_err();
    assert_eq!(refused.code, codes::TRY_LATER);
}
