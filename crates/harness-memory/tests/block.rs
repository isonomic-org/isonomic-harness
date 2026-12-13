// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory block: the profile budgets, the order (pinned, then
//! instructions and preferences, then the most used and newest), and the
//! budget holding for 2,000 memories on the smallest profile.

use harness_core::*;
use harness_memory::block::*;
use harness_memory::contract::wait;
use harness_memory::*;

fn store_with(n: usize) -> FakeMemoryStore {
    let s = FakeMemoryStore::new();
    for i in 0..n {
        let text = format!("Fact number {i} about the person, kept short.");
        wait(s.save(Write::new(Place::user(), text, i as Millis))).unwrap();
    }
    s
}

#[test]
fn each_profile_has_its_budget() {
    assert_eq!(
        budget(Some(&Profile::Intel)),
        Budget {
            tokens: 600,
            search: 5
        }
    );
    assert_eq!(
        budget(Some(&Profile::Low)),
        Budget {
            tokens: 600,
            search: 5
        }
    );
    assert_eq!(
        budget(None),
        Budget {
            tokens: 600,
            search: 5
        }
    );
    assert_eq!(
        budget(Some(&Profile::Standard)),
        Budget {
            tokens: 1_500,
            search: 10
        }
    );
    assert_eq!(
        budget(Some(&Profile::High)),
        Budget {
            tokens: 3_000,
            search: 10
        }
    );
}

#[test]
fn the_frame_costs_what_it_says() {
    use harness_log::recall::{MEMORY_CLOSE, MEMORY_NOTE, MEMORY_OPEN};
    let frame = MEMORY_OPEN.len() + MEMORY_NOTE.len() + MEMORY_CLOSE.len() + 3;
    assert!(
        FRAME_TOKENS * 4 >= frame as u64,
        "the frame is {frame} bytes"
    );
}

#[test]
fn pinned_then_instructions_and_preferences_then_most_used_and_newest() {
    let s = FakeMemoryStore::new();
    let save = |text: &str, kind: MemoryKind, at: Millis| {
        let mut w = Write::new(Place::user(), text, at);
        w.kind = kind;
        wait(s.save(w)).unwrap().memory.reference.id
    };
    let old = save("Lives in Porto.", MemoryKind::Fact, 1);
    let new = save("Has two cats.", MemoryKind::Fact, 2);
    let used = save("Works from home.", MemoryKind::Fact, 0);
    let pref = save("Answer briefly.", MemoryKind::Preference, 0);
    let rule = save("Always give metric units.", MemoryKind::Instruction, 0);
    let pinned = save("Is called Sam.", MemoryKind::Fact, 0);
    wait(s.pin(&pinned, true)).unwrap();
    wait(s.used(std::slice::from_ref(&used)));
    let placed = place(wait(s.list(&Place::user())), 3_000);
    let ids: Vec<MemoryId> = placed.iter().map(|m| m.reference.id.clone()).collect();
    assert_eq!(ids, [pinned, rule, pref, used, new, old]);
}

#[test]
fn the_budget_holds_for_two_thousand_memories_on_the_smallest_profile() {
    let s = store_with(MAX_PER_SCOPE);
    let all = wait(s.list(&Place::user()));
    assert_eq!(all.len(), 2_000);
    let tokens = budget(Some(&Profile::Low)).tokens;
    let t0 = std::time::Instant::now();
    let placed = place(all, tokens);
    let took = t0.elapsed();
    assert!(!placed.is_empty());
    assert!(cost(&placed) <= tokens, "{} tokens", cost(&placed));
    // The release build is held to 20 ms by `cargo xtask report`; a test
    // build gets room.
    assert!(took.as_millis() < 500, "{took:?}");
    // A longer memory that does not fit is passed over for shorter ones.
    let mut w = Write::new(Place::app("chat", None), "x".repeat(MAX_CHARS), 0);
    w.kind = MemoryKind::Instruction;
    let long = wait(s.save(w)).unwrap().memory;
    let short = wait(s.save(Write::new(Place::app("chat", None), "Short.", 0)))
        .unwrap()
        .memory;
    let placed = place(vec![long, short.clone()], 60);
    assert_eq!(refs(&placed), vec![short.reference]);
    assert!(place(wait(s.list(&Place::user())), FRAME_TOKENS - 1).is_empty());
}
