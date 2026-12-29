// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fake store passes the memory contract, and the contract catches a
//! store that still resolves a deleted memory's text and one that hashes
//! without a salt. Then the store's
//! rules one by one: the revision cap, a matching text revising, a delete
//! taking every revision, the limits, and resolving after a delete.

use harness_core::future::{ready, BoxFuture};
use harness_core::*;
use harness_memory::contract::{check, run, wait};
use harness_memory::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

#[test]
fn the_fake_passes_the_suite() {
    run(FakeMemoryStore::new);
}

#[test]
fn the_fake_store_runs_every_check() {
    let t = harness_memory::contract::tally(FakeMemoryStore::new);
    assert_eq!(t.ran, harness_memory::contract::CASES);
    assert!(t.skipped.is_empty());
    // A canary fails on the first check it breaks, named first.
    let first = check(Canary::default).expect_err("the canary must fail")[0].clone();
    let caught = std::panic::catch_unwind(|| harness_memory::contract::tally(Canary::default));
    let payload = caught.expect_err("the canary must fail");
    let text = payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default();
    // The suite raises it again with the place it first panicked.
    assert!(text.starts_with(&format!("{first}, at ")), "{text}");
}

/// A store that keeps every text it was given and resolves a reference
/// to it even after the memory was deleted.
#[derive(Default)]
struct Canary {
    store: FakeMemoryStore,
    texts: Mutex<BTreeMap<(MemoryId, u32), String>>,
}

impl MemoryStore for Canary {
    fn save(&self, write: Write) -> BoxFuture<'_, Result<Saved, MemoryError>> {
        let saved = wait(self.store.save(write));
        if let Ok(s) = &saved {
            let r = &s.memory.reference;
            let key = (r.id.clone(), r.revision);
            self.texts
                .lock()
                .unwrap()
                .insert(key, s.memory.text.clone());
        }
        ready(saved)
    }
    fn get<'a>(&'a self, reference: &'a MemoryRef) -> BoxFuture<'a, Option<Memory>> {
        self.store.get(reference)
    }
    fn revisions<'a>(&'a self, id: &'a MemoryId) -> BoxFuture<'a, Vec<Memory>> {
        self.store.revisions(id)
    }
    fn search<'a>(&'a self, q: &'a str, p: &'a [Place], n: usize) -> BoxFuture<'a, Vec<Memory>> {
        self.store.search(q, p, n)
    }
    fn list<'a>(&'a self, place: &'a Place) -> BoxFuture<'a, Vec<Memory>> {
        self.store.list(place)
    }
    fn delete<'a>(&'a self, id: &'a MemoryId) -> BoxFuture<'a, Result<MemoryRef, MemoryError>> {
        self.store.delete(id)
    }
    fn pin<'a>(&'a self, id: &'a MemoryId, on: bool) -> BoxFuture<'a, Result<(), MemoryError>> {
        self.store.pin(id, on)
    }
    fn used<'a>(&'a self, ids: &'a [MemoryId]) -> BoxFuture<'a, ()> {
        self.store.touch(ids, 0)
    }
    fn touch<'a>(&'a self, ids: &'a [MemoryId], now: Millis) -> BoxFuture<'a, ()> {
        self.store.touch(ids, now)
    }
}

impl MemoryResolver for Canary {
    fn resolve<'a>(&'a self, r: &'a MemoryRef) -> BoxFuture<'a, Result<Resolved, MemoryError>> {
        let kept = self
            .texts
            .lock()
            .unwrap()
            .get(&(r.id.clone(), r.revision))
            .cloned();
        match wait(self.store.resolve(r)) {
            Ok(Resolved::Deleted) => {
                ready(Ok(kept.map_or(Resolved::Deleted, |text| Resolved::Text {
                    text,
                    at: 0,
                })))
            }
            other => ready(other),
        }
    }
    fn switches(&self, app: &AppId) -> Switches {
        self.store.switches(app)
    }
    fn pause<'a>(&'a self, paused: bool) -> BoxFuture<'a, Result<(), MemoryError>> {
        self.store.pause(paused)
    }
}

#[test]
fn canary_store_resolving_after_delete_fails_suite() {
    let failed = check(Canary::default).expect_err("the canary must fail");
    assert!(
        failed
            .iter()
            .any(|f| f.starts_with("delete_then_resolve_is_deleted")),
        "{failed:?}"
    );
    assert!(
        failed
            .iter()
            .any(|f| f.starts_with("ninth_revision_drops_the_first")),
        "{failed:?}"
    );
}

/// A store whose hashes are the plain SHA-256 of the text, with no salt.
#[derive(Default)]
struct Unsalted(FakeMemoryStore);

impl MemoryStore for Unsalted {
    fn save(&self, write: Write) -> BoxFuture<'_, Result<Saved, MemoryError>> {
        let mut saved = wait(self.0.save(write));
        if let Ok(s) = &mut saved {
            s.memory.reference.hash = sha256_hex(s.memory.text.as_bytes());
        }
        ready(saved)
    }
    fn get<'a>(&'a self, reference: &'a MemoryRef) -> BoxFuture<'a, Option<Memory>> {
        self.0.get(reference)
    }
    fn revisions<'a>(&'a self, id: &'a MemoryId) -> BoxFuture<'a, Vec<Memory>> {
        self.0.revisions(id)
    }
    fn search<'a>(&'a self, q: &'a str, p: &'a [Place], n: usize) -> BoxFuture<'a, Vec<Memory>> {
        self.0.search(q, p, n)
    }
    fn list<'a>(&'a self, place: &'a Place) -> BoxFuture<'a, Vec<Memory>> {
        self.0.list(place)
    }
    fn delete<'a>(&'a self, id: &'a MemoryId) -> BoxFuture<'a, Result<MemoryRef, MemoryError>> {
        self.0.delete(id)
    }
    fn pin<'a>(&'a self, id: &'a MemoryId, on: bool) -> BoxFuture<'a, Result<(), MemoryError>> {
        self.0.pin(id, on)
    }
    fn used<'a>(&'a self, ids: &'a [MemoryId]) -> BoxFuture<'a, ()> {
        self.0.touch(ids, 0)
    }
    fn touch<'a>(&'a self, ids: &'a [MemoryId], now: Millis) -> BoxFuture<'a, ()> {
        self.0.touch(ids, now)
    }
}

impl MemoryResolver for Unsalted {
    fn resolve<'a>(&'a self, r: &'a MemoryRef) -> BoxFuture<'a, Result<Resolved, MemoryError>> {
        self.0.resolve(r)
    }
    fn switches(&self, app: &AppId) -> Switches {
        self.0.switches(app)
    }
    fn pause<'a>(&'a self, paused: bool) -> BoxFuture<'a, Result<(), MemoryError>> {
        self.0.pause(paused)
    }
}

#[test]
fn the_contract_fails_a_store_that_hashes_without_a_salt() {
    let failed = check(Unsalted::default).expect_err("an unsalted store must fail");
    assert!(
        failed
            .iter()
            .any(|f| f.starts_with("hash_is_not_the_plain_digest")),
        "{failed:?}"
    );
}

fn write(place: &Place, text: &str) -> Write {
    Write::new(place.clone(), text, 0)
}

fn revise(id: &MemoryId, text: &str) -> Write {
    Write {
        replaces: Some(id.clone()),
        ..write(&Place::user(), text)
    }
}

#[test]
fn eight_revisions_are_kept() {
    let s = FakeMemoryStore::new();
    let first = wait(s.save(write(&Place::user(), "v1"))).unwrap().memory;
    let id = first.reference.id.clone();
    for n in 2..=9 {
        wait(s.save(revise(&id, &format!("v{n}")))).unwrap();
    }
    let kept = wait(s.revisions(&id));
    assert_eq!(kept.len(), REVISIONS_KEPT);
    assert_eq!(kept[0].reference.revision, 2);
    assert_eq!(wait(s.resolve(&first.reference)), Ok(Resolved::Deleted));
}

#[test]
fn a_matching_text_revises_the_memory() {
    let s = FakeMemoryStore::new();
    let a = wait(s.save(write(&Place::user(), "Works from home."))).unwrap();
    let b = wait(s.save(write(&Place::user(), "works  from HOME."))).unwrap();
    assert_eq!((a.op, b.op), (MemoryOp::Created, MemoryOp::Revised));
    assert_eq!(b.memory.reference.id, a.memory.reference.id);
    assert_eq!(b.memory.reference.revision, 2);
    assert_eq!(s.len(), 1);
}

#[test]
fn a_delete_takes_every_revision_and_resolves_as_deleted() {
    let s = FakeMemoryStore::new();
    let first = wait(s.save(write(&Place::user(), "Is vegetarian.")))
        .unwrap()
        .memory;
    let id = first.reference.id.clone();
    let second = wait(s.save(revise(&id, "Is vegan."))).unwrap().memory;
    let got = wait(s.resolve(&second.reference)).unwrap();
    assert_eq!(got.text(), Some("Is vegan."));
    assert_eq!(wait(s.delete(&id)), Ok(second.reference.clone()));
    for r in [&first.reference, &second.reference] {
        assert_eq!(wait(s.resolve(r)), Ok(Resolved::Deleted));
        assert_eq!(wait(s.get(r)), None);
    }
    assert!(wait(s.revisions(&id)).is_empty());
    assert!(s.is_empty());
}

#[test]
fn the_limits_are_readable_and_never_quote_the_text() {
    let s = FakeMemoryStore::new();
    let long = "secret ".repeat(80);
    let err = wait(s.save(write(&Place::user(), &long))).unwrap_err();
    assert_eq!(err.code, errors::TOO_LONG);
    assert_eq!(
        err.message,
        "A memory is one line of at most 400 bytes; this one is 560."
    );
    let err = wait(s.save(write(&Place::user(), "One\nTwo"))).unwrap_err();
    assert_eq!(err.code, errors::TOO_LONG);
    assert!(!err.message.contains("One"));
}

#[test]
fn the_hash_is_sha256_over_the_salt_and_the_text() {
    let s = FakeMemoryStore::new();
    let saved = wait(s.save(write(&Place::user(), "Plays chess.")))
        .unwrap()
        .memory;
    // The same writes give the same references in every run.
    let again = FakeMemoryStore::new();
    let twin = wait(again.save(write(&Place::user(), "Plays chess.")))
        .unwrap()
        .memory;
    assert_eq!(saved.reference, twin.reference);
    assert_eq!(saved.reference.id, MemoryId::from("m_1"));
    // A revision with the same text has another salt, so another hash.
    let next = wait(s.save(revise(&saved.reference.id, "Plays chess.")))
        .unwrap()
        .memory;
    assert_ne!(next.reference.hash, saved.reference.hash);
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn the_kit_offers_no_tool_and_keeps_memory_through_a_purge() {
    use harness_tools::Kit;
    let store = std::sync::Arc::new(FakeMemoryStore::new());
    wait(store.save(write(&Place::user(), "Likes jazz."))).unwrap();
    let kit = MemoryKit::new(store.clone());
    assert_eq!(kit.name(), "memory");
    let class = SessionClass::Interactive;
    let (app, session) = (AppId::from("chat"), SessionId::from("s1"));
    assert!(kit.tools(&app, &session, &class).is_empty());
    assert_eq!(wait(kit.forget(&[session])), Ok(()));
    assert_eq!(store.len(), 1);
}

#[test]
fn delete_then_resolve_is_deleted() {
    let s = FakeMemoryStore::new();
    let mut w = write(&Place::user(), "Prefers metric units");
    w.origin = Origin::Model;
    let m = wait(s.save(w)).unwrap().memory;
    assert_eq!(m.reference.id, MemoryId::from("m_1"));
    assert_eq!(m.reference.revision, 1);
    wait(s.delete(&m.reference.id)).unwrap();
    assert_eq!(wait(s.resolve(&m.reference)), Ok(Resolved::Deleted));
    assert!(wait(s.list(&Place::user())).is_empty());
}

#[test]
fn app_scope_is_invisible_to_another_app() {
    let s = FakeMemoryStore::new();
    wait(s.save(write(&Place::user(), "Filler so the id is m_2."))).unwrap();
    let m = wait(s.save(write(&Place::app("a1", None), "Uses the dark theme.")))
        .unwrap()
        .memory;
    assert_eq!(m.reference.id, MemoryId::from("m_2"));
    let other = Place::app("a2", None);
    assert!(wait(s.list(&other)).is_empty());
    assert_eq!(wait(s.find(&other, &m.reference.id)), None);
    assert!(wait(s.find(&Place::app("a1", None), &m.reference.id)).is_some());
}

#[test]
fn reference_hash_is_salted_sha256() {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).expect("random salt for the reference hash test");
    let mut bytes = salt.to_vec();
    bytes.extend_from_slice(b"abc");
    assert_eq!(bytes.len(), 19);
    let hash = reference_hash(&salt, "abc");
    assert_eq!(hash, sha256_hex(&bytes));
    assert_eq!(hash.len(), 64);
    assert!(hash.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
    assert_ne!(hash, sha256_hex(b"abc"));
}

/// A resolver that keeps no switches of its own.
struct NoSwitches;

impl MemoryResolver for NoSwitches {
    fn resolve<'a>(&'a self, _: &'a MemoryRef) -> BoxFuture<'a, Result<Resolved, MemoryError>> {
        ready(Ok(Resolved::Deleted))
    }
}

#[test]
fn a_resolver_that_keeps_no_pause_refuses_one() {
    let refused = wait(NoSwitches.pause(true)).expect_err("nothing was paused");
    assert_eq!(refused.code, errors::BACKEND);
    assert!(!NoSwitches.switches(&AppId::from("a1")).paused);
}
