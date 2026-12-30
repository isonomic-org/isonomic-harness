// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Memory and remote models through the host (rule MEM-08): a session
//! whose model is remote reads no memory until the person allows it, and
//! its memory tools answer `memory.off`; a local model, or a remote one
//! the person allowed, reads the block.

mod memory_bench;

use harness_core::contract::wait;
use harness_core::*;
use harness_host::*;
use harness_memory::{MemoryStore, Place, Switches, Write};
use memory_bench::*;

const TEA: &str = "Prefers green tea in the afternoon.";

/// The bench with a second preset, `far`, whose model is remote, and one
/// saved memory.
fn remote_bench() -> Bench {
    let b = bench();
    let far = PRESET
        .replace("id = \"mem\"", "id = \"far\"")
        .replace("local:scripted", "test:scripted");
    b.m.block_on(b.m.host.put_preset(&b.a, far)).unwrap();
    wait(b.m.memory.save(Write::new(Place::user(), TEA, 0))).unwrap();
    b
}

fn create(b: &Bench, preset: &str) -> SessionId {
    let made =
        b.m.host
            .create_session(&b.a, &PresetId::from(preset), CreateOptions::default());
    b.m.block_on(made).unwrap()
}

fn policies(b: &Bench, s: &SessionId) -> (Option<MemoryPolicy>, Option<MemoryPolicy>) {
    let log = b.m.log(s);
    let ctx = log.iter().find_map(|e| match &e.event {
        Event::System(x) if x.origin == SystemOrigin::Context => Some(x.memory_policy.clone()),
        _ => None,
    });
    let step = log.iter().rev().find_map(|e| match &e.event {
        Event::StepStart(x) => Some(x.memory_policy.clone()),
        _ => None,
    });
    (ctx.flatten(), step.flatten())
}

/// The last request's bytes and whether it carries the memory tag.
fn last_request(b: &Bench) -> (String, bool) {
    let reqs = b.m.model.requests.lock().unwrap();
    let last = reqs.last().expect("a request");
    let tagged = last.privacy.contains(&PrivacyTag::ContainsMemory);
    (String::from_utf8(last.bytes()).unwrap(), tagged)
}

#[test]
fn a_remote_model_reads_no_memory_without_the_persons_permission() {
    let b = remote_bench();
    let s = create(&b, "far");
    b.say(&s, "Hello.");
    let (json, tagged) = last_request(&b);
    assert!(!json.contains("green tea"), "{json}");
    assert!(!tagged, "no memory, no tag");
    let withheld = Some(MemoryPolicy::Withheld);
    assert_eq!(policies(&b, &s), (withheld.clone(), withheld));
    // Its memory tools answer as memory off, and save nothing.
    b.say(&s, SAID);
    let input = write_input(
        FACT,
        0,
        "our club meets on the first Thursday of each month",
    );
    b.call(&s, "memory_write", input, "Remember that.");
    let r = b.results(&s).pop().expect("a result");
    assert_eq!(code(&r), Some("memory.off"), "{r:?}");
    assert_eq!(b.m.memory.len(), 1);
}

#[test]
fn a_remote_model_the_person_allowed_reads_the_block() {
    let b = remote_bench();
    let switches = Switches {
        remote_allowed: true,
        ..Switches::default()
    };
    b.m.memory.set_switches(&AppId::from("chat"), switches);
    let s = create(&b, "far");
    b.say(&s, "Hello.");
    let (json, tagged) = last_request(&b);
    assert!(json.contains("green tea"), "{json}");
    assert!(tagged);
    let used = Some(MemoryPolicy::Used);
    assert_eq!(policies(&b, &s), (used.clone(), used));
}

#[test]
fn a_local_model_reads_the_block_and_taking_permission_back_withholds_it() {
    let b = remote_bench();
    let s = create(&b, "mem");
    b.say(&s, "Hello.");
    let (json, _) = last_request(&b);
    assert!(json.contains("green tea"), "{json}");
    // The block placed for a remote model the person allowed is withheld
    // at once when they take the permission back.
    let allowed = Switches {
        remote_allowed: true,
        ..Switches::default()
    };
    b.m.memory.set_switches(&AppId::from("chat"), allowed);
    let far = create(&b, "far");
    b.say(&far, "Hello.");
    assert!(last_request(&b).0.contains("green tea"));
    b.m.memory
        .set_switches(&AppId::from("chat"), Switches::default());
    b.say(&far, "And again.");
    let (json, tagged) = last_request(&b);
    assert!(!json.contains("green tea"), "{json}");
    assert!(json.contains("[memory withheld]"), "{json}");
    assert!(!tagged);
}
