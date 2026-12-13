// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! MemoryHost carries the fake memory store under the memory kit, and a
//! purge of an app's sessions keeps memory.

use harness_core::*;
use harness_host::*;
use harness_memory::contract::wait;
use harness_memory::{Place, Write};

#[test]
fn memory_host_carries_the_store_and_a_purge_keeps_memory() {
    let m = MemoryHost::new();
    let a = m.caller(&m.app_token("chat", AppKind::FirstParty));
    let made = m
        .host
        .create_session(&a, &PresetId::from("test"), CreateOptions::default());
    let s = m.block_on(made).unwrap();
    let write = Write {
        place: Place::app("chat", None),
        text: "Prefers metric units.".into(),
        replaces: None,
        at: 0,
    };
    // Through the host's own names for the traits.
    let store: &dyn MemoryStore = m.memory.as_ref();
    let saved = wait(store.save(write)).unwrap().memory;
    let shell = m.caller(&m.shell_token());
    m.block_on(m.host.purge(&shell, &AppId::from("chat")))
        .unwrap();
    assert!(m.log(&s).is_empty());
    let resolver: &dyn MemoryResolver = m.memory.as_ref();
    assert_eq!(
        wait(resolver.resolve(&saved.reference)),
        Ok(Resolved::Text("Prefers metric units.".into()))
    );
}
