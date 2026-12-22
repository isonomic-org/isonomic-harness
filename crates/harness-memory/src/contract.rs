// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory contract: what every store and resolver must do. The fake
//! passes it here; the engine's store runs the same suite over its
//! database. [`check`] names every check that failed; [`run`] panics with
//! them.

use crate::*;
use harness_core::contract::Tally;
use harness_core::future::BoxFuture;

/// Run a future to its end on this thread, polling it again whenever it
/// wakes, for at most [`harness_core::contract::WAIT_MAX`], then
/// panicking with `did not finish`. The suite calls the store this way, so
/// a store whose futures need a runtime to move on runs the suite through
/// a wrapper that waits for each call on that runtime and answers with a
/// ready future.
pub fn wait<T>(f: BoxFuture<'_, T>) -> T {
    harness_core::contract::wait(f)
}

/// What the suite runs on: a store that resolves its own references.
pub trait Store: MemoryStore + MemoryResolver {}

impl<T: MemoryStore + MemoryResolver> Store for T {}

type Check<S> = (&'static str, fn(&S) -> Result<(), String>);

/// The whole suite, each check on a new store from `make`. Panics with
/// the names and reasons of the checks that failed.
pub fn run<S: Store>(make: impl Fn() -> S) {
    if let Err(failed) = check(make) {
        panic!("the memory contract failed:\n{}", failed.join("\n"));
    }
}

/// The number of checks [`tally`] runs.
pub const CASES: usize = 14;

/// Every check, by name.
fn checks<S: Store>() -> [Check<S>; CASES] {
    [
        ("a write is created and resolves", created),
        ("a revision leaves the earlier one as it was", revised),
        ("a matching text is a new revision", dedup),
        ("only the latest revisions are kept", revision_cap),
        ("a delete takes every revision", deleted),
        ("a reference with another hash is refused", hash_mismatch),
        ("every hash is salted", salted),
        ("the size limits", limits),
        ("the scope limit", scope_full),
        ("a revision stays where its memory is", other_place),
        ("search is within the places asked", search),
        ("a list is of a scope or a container", list),
        (
            "a revision keeps what it is and where it came from",
            described,
        ),
        ("a pin and the uses are of the memory", pin_and_uses),
    ]
}

/// The whole suite, each check on a new store from `make`, counted and
/// named. Panics on the first check that fails, with its name first.
pub fn tally<S: Store>(make: impl Fn() -> S) -> Tally {
    let mut t = Tally::new();
    for (name, f) in checks::<S>() {
        t.case(name, || f(&make()).unwrap_or_else(|why| panic!("{why}")));
    }
    t
}

/// The whole suite, each check on a new store from `make`: the checks
/// that failed, each with its reason.
pub fn check<S: Store>(make: impl Fn() -> S) -> Result<(), Vec<String>> {
    let checks = checks::<S>();
    let failed: Vec<String> = checks
        .iter()
        .filter_map(|(name, f)| f(&make()).err().map(|why| format!("{name}: {why}")))
        .collect();
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed)
    }
}

fn expect(ok: bool, why: impl FnOnce() -> String) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(why())
    }
}

fn write(place: &Place, text: &str, at: Millis) -> Write {
    Write::new(place.clone(), text, at)
}

fn save<S: Store>(s: &S, w: Write) -> Result<Saved, String> {
    wait(s.save(w)).map_err(|e| format!("a write was refused: {e}"))
}

fn code<S: Store>(s: &S, w: Write) -> Option<&'static str> {
    wait(s.save(w)).err().map(|e| e.code)
}

fn resolves<S: Store>(s: &S, r: &MemoryRef) -> Result<Resolved, String> {
    wait(s.resolve(r)).map_err(|e| format!("resolve failed: {e}"))
}

fn created<S: Store>(s: &S) -> Result<(), String> {
    let saved = save(s, write(&Place::user(), "Prefers tea in the morning.", 1))?;
    let r = &saved.memory.reference;
    expect(saved.op == MemoryOp::Created && r.revision == 1, || {
        format!("{:?} revision {}", saved.op, r.revision)
    })?;
    expect(
        r.hash.len() == 64 && r.hash.bytes().all(|b| b.is_ascii_hexdigit()),
        || format!("the hash {:?} is not SHA-256 in hex", r.hash),
    )?;
    let text = Resolved::Text {
        text: "Prefers tea in the morning.".into(),
        at: 1,
    };
    expect(resolves(s, r)? == text, || {
        "it resolved to another text or time".into()
    })?;
    let got = wait(s.get(r)).map(|m| m.text);
    expect(
        got.as_deref() == Some("Prefers tea in the morning."),
        || format!("get gave {got:?}"),
    )
}

fn revised<S: Store>(s: &S) -> Result<(), String> {
    let first = save(s, write(&Place::user(), "Lives in Lisbon.", 1))?.memory;
    let mut w = write(&Place::user(), "Lives in Porto.", 2);
    w.replaces = Some(first.reference.id.clone());
    let second = save(s, w)?;
    let r = &second.memory.reference;
    expect(second.op == MemoryOp::Revised, || {
        format!("{:?}", second.op)
    })?;
    expect(r.id == first.reference.id && r.revision == 2, || {
        format!("{} revision {}", r.id, r.revision)
    })?;
    expect(r.hash != first.reference.hash, || {
        "the hash did not change".into()
    })?;
    let old = resolves(s, &first.reference)?;
    expect(old.text() == Some("Lives in Lisbon."), || {
        format!("revision 1 resolved to {old:?}")
    })?;
    let all = wait(s.revisions(&r.id)).len();
    expect(all == 2, || format!("{all} revisions kept"))
}

fn dedup<S: Store>(s: &S) -> Result<(), String> {
    let app = Place::app("chat", None);
    let first = save(s, write(&app, "Likes short answers.", 1))?.memory;
    let again = save(s, write(&app, "  likes SHORT   answers. ", 2))?;
    expect(again.op == MemoryOp::Revised, || format!("{:?}", again.op))?;
    expect(again.memory.reference.id == first.reference.id, || {
        "a matching text made a new memory".into()
    })?;
    // The same text anywhere else is a memory of its own: in another
    // scope, for another app, in another container of the same app.
    let mut ids = vec![first.reference.id];
    let rooms = [
        Place::user(),
        Place::app("docs", None),
        Place::app("chat", Some("x")),
    ];
    for (n, room) in rooms.iter().enumerate() {
        let made = save(s, write(room, "Likes short answers.", 3 + n as Millis))?;
        let id = made.memory.reference.id;
        expect(made.op == MemoryOp::Created && !ids.contains(&id), || {
            format!("a matching text in another place ({room:?}) revised a memory")
        })?;
        ids.push(id);
    }
    Ok(())
}

fn revision_cap<S: Store>(s: &S) -> Result<(), String> {
    let first = save(s, write(&Place::user(), "Note 1.", 1))?.memory;
    let id = first.reference.id.clone();
    let mut refs = vec![first.reference];
    for n in 2..=12 {
        let mut w = write(&Place::user(), &format!("Note {n}."), n);
        w.replaces = Some(id.clone());
        refs.push(save(s, w)?.memory.reference);
    }
    let kept: Vec<u32> = wait(s.revisions(&id))
        .iter()
        .map(|m| m.reference.revision)
        .collect();
    expect(kept == (3..=12).collect::<Vec<u32>>(), || {
        format!("kept revisions {kept:?}")
    })?;
    for old in &refs[..2] {
        expect(wait(s.get(old)).is_none(), || {
            format!("revision {} is still given", old.revision)
        })?;
        let r = resolves(s, old)?;
        expect(r == Resolved::Deleted, || {
            format!("revision {} resolved to {r:?}", old.revision)
        })?;
    }
    let last = resolves(s, &refs[11])?;
    expect(last.text() == Some("Note 12."), || format!("{last:?}"))
}

fn deleted<S: Store>(s: &S) -> Result<(), String> {
    let first = save(s, write(&Place::user(), "Has a cat called Miso.", 1))?.memory;
    let id = first.reference.id.clone();
    let mut w = write(&Place::user(), "Has two cats.", 2);
    w.replaces = Some(id.clone());
    let second = save(s, w)?.memory;
    let gone = wait(s.delete(&id)).map_err(|e| format!("delete failed: {e}"))?;
    expect(gone == second.reference, || format!("delete gave {gone:?}"))?;
    for r in [&first.reference, &second.reference] {
        let resolved = resolves(s, r)?;
        expect(resolved == Resolved::Deleted, || {
            format!(
                "revision {} resolved to {resolved:?} after the delete",
                r.revision
            )
        })?;
        expect(wait(s.get(r)).is_none(), || {
            format!("revision {} is given after the delete", r.revision)
        })?;
    }
    expect(wait(s.revisions(&id)).is_empty(), || {
        "revisions are left".into()
    })?;
    let found = wait(s.search("cats", &[Place::user()], 10));
    expect(found.is_empty(), || "search finds it".into())?;
    expect(wait(s.list(&Place::user())).is_empty(), || {
        "list has it".into()
    })?;
    let again = wait(s.delete(&id)).err().map(|e| e.code);
    expect(again == Some(errors::NOT_FOUND), || {
        format!("a second delete: {again:?}")
    })
}

fn hash_mismatch<S: Store>(s: &S) -> Result<(), String> {
    let saved = save(s, write(&Place::user(), "Takes the train.", 1))?.memory;
    let forged = MemoryRef {
        hash: "0".repeat(64),
        ..saved.reference
    };
    let got = wait(s.resolve(&forged));
    let code = got.as_ref().err().map(|e| e.code);
    expect(code == Some(errors::HASH_MISMATCH), || {
        format!("resolve gave {got:?}")
    })?;
    expect(wait(s.get(&forged)).is_none(), || {
        "get gave the text".into()
    })
}

fn limits<S: Store>(s: &S) -> Result<(), String> {
    let longest = "é".repeat(MAX_CHARS);
    save(s, write(&Place::user(), &longest, 1))?;
    let over = format!("{longest}x");
    let refused = wait(s.save(write(&Place::user(), &over, 2)));
    let err = refused.err().ok_or("a text over the limit was saved")?;
    expect(err.code == errors::TOO_LONG, || err.code.to_owned())?;
    expect(!err.message.contains("éé"), || {
        "the refusal quotes the text".into()
    })?;
    let blank = code(s, write(&Place::user(), " \n ", 3));
    expect(blank == Some(errors::EMPTY), || {
        format!("blank text: {blank:?}")
    })
}

fn scope_full<S: Store>(s: &S) -> Result<(), String> {
    let mut last = None;
    for n in 0..MAX_PER_SCOPE {
        let room = Place::app("chat", Some(if n % 2 == 0 { "a" } else { "b" }));
        last = Some(save(s, write(&room, &format!("Fact {n}."), n as Millis))?);
    }
    let full = code(s, write(&Place::app("chat", None), "One more.", 0));
    expect(full == Some(errors::SCOPE_FULL), || {
        format!("the next write: {full:?}")
    })?;
    save(s, write(&Place::app("docs", None), "One more.", 0))?;
    save(s, write(&Place::user(), "One more.", 0))?;
    // A revision is not a new memory.
    let again = save(s, write(&Place::app("chat", Some("a")), "fact 0.", 0))?;
    expect(again.op == MemoryOp::Revised, || format!("{:?}", again.op))?;
    // A delete makes room for one memory, whatever revisions are kept.
    let last = last.ok_or("the scope holds nothing")?.memory.reference.id;
    wait(s.delete(&last)).map_err(|e| format!("delete failed: {e}"))?;
    let room = save(s, write(&Place::app("chat", None), "One more.", 0))?;
    expect(room.op == MemoryOp::Created, || format!("{:?}", room.op))?;
    let full = code(s, write(&Place::app("chat", None), "And another.", 0));
    expect(full == Some(errors::SCOPE_FULL), || {
        format!("the write after the room was taken: {full:?}")
    })
}

/// The same text in two memories hashes differently, and no hash is the
/// plain SHA-256 of its text: a store that hashes without a salt fails.
fn salted<S: Store>(s: &S) -> Result<(), String> {
    let text = "Takes the train to work.";
    let one = save(s, write(&Place::user(), text, 1))?.memory;
    let two = save(s, write(&Place::app("chat", None), text, 2))?.memory;
    expect(one.reference.id != two.reference.id, || {
        "two places made one memory".into()
    })?;
    expect(one.reference.hash != two.reference.hash, || {
        "the same text in two memories has the same hash".into()
    })?;
    let plain = sha256_hex(text.as_bytes());
    expect(
        one.reference.hash != plain && two.reference.hash != plain,
        || "a hash is the plain SHA-256 of the text".into(),
    )
}

fn other_place<S: Store>(s: &S) -> Result<(), String> {
    let saved = save(s, write(&Place::user(), "Speaks Dutch.", 1))?.memory;
    let mut w = write(&Place::app("chat", None), "Speaks Dutch and French.", 2);
    w.replaces = Some(saved.reference.id);
    let moved = code(s, w);
    expect(moved == Some(errors::OTHER_PLACE), || format!("{moved:?}"))?;
    let mut w = write(&Place::user(), "Speaks French.", 3);
    w.replaces = Some(MemoryId::from("mem_none"));
    let unknown = code(s, w);
    expect(unknown == Some(errors::NOT_FOUND), || {
        format!("{unknown:?}")
    })
}

fn texts(found: &[Memory]) -> Vec<&str> {
    found.iter().map(|m| m.text.as_str()).collect()
}

fn search<S: Store>(s: &S) -> Result<(), String> {
    let chat = Place::app("chat", Some("work"));
    save(s, write(&Place::user(), "Drinks green tea.", 1))?;
    save(s, write(&chat, "The team drinks tea at four.", 2))?;
    save(
        s,
        write(&Place::app("docs", None), "Tea is in the kitchen.", 3),
    )?;
    let first = save(s, write(&Place::user(), "Drinks coffee.", 4))?.memory;
    let mut w = write(&Place::user(), "Drinks black tea now.", 5);
    w.replaces = Some(first.reference.id);
    save(s, w)?;
    let mine = [Place::user(), Place::app("chat", None)];
    let found = wait(s.search("TEA drinks", &mine, 10));
    let want = [
        "Drinks black tea now.",
        "The team drinks tea at four.",
        "Drinks green tea.",
    ];
    expect(texts(&found) == want, || {
        format!("found {:?}", texts(&found))
    })?;
    let one = wait(s.search("tea", &mine, 1));
    expect(one.len() == 1, || format!("limit 1 gave {}", one.len()))?;
    let other = [Place::app("chat", Some("home"))];
    let none = wait(s.search("tea", &other, 10));
    expect(none.is_empty(), || {
        format!("another container: {:?}", texts(&none))
    })?;
    let old = wait(s.search("coffee", &mine, 10));
    expect(old.is_empty(), || "search found an earlier revision".into())
}

fn list<S: Store>(s: &S) -> Result<(), String> {
    save(s, write(&Place::app("chat", Some("a")), "One.", 1))?;
    save(s, write(&Place::app("chat", None), "Two.", 2))?;
    save(s, write(&Place::app("chat", Some("b")), "Three.", 3))?;
    save(s, write(&Place::agent("helper"), "Four.", 4))?;
    let all = wait(s.list(&Place::app("chat", None)));
    expect(texts(&all) == ["One.", "Two.", "Three."], || {
        format!("the scope: {:?}", texts(&all))
    })?;
    let b = wait(s.list(&Place::app("chat", Some("b"))));
    expect(texts(&b) == ["Three."], || {
        format!("a container: {:?}", texts(&b))
    })?;
    let agent = wait(s.list(&Place::agent("helper")));
    expect(texts(&agent) == ["Four."], || {
        format!("an agent: {:?}", texts(&agent))
    })
}

fn described<S: Store>(s: &S) -> Result<(), String> {
    let source = Source {
        session: SessionId::from("ses_0001"),
        seq: 7,
    };
    let mut w = write(&Place::user(), "Answer briefly.", 1);
    w.kind = MemoryKind::Preference;
    w.origin = Origin::Model;
    w.source = Some(source.clone());
    w.sensitive = true;
    let first = save(s, w)?.memory;
    let fields = |m: &Memory| (m.kind, m.origin, m.source.clone(), m.sensitive);
    let want = (MemoryKind::Preference, Origin::Model, Some(source), true);
    expect(fields(&first) == want, || {
        format!("saved as {:?}", fields(&first))
    })?;
    let got = wait(s.get(&first.reference)).ok_or("get gave nothing")?;
    expect(fields(&got) == want, || format!("got {:?}", fields(&got)))?;
    let mut w = write(&Place::user(), "Answer in full sentences.", 2);
    w.replaces = Some(first.reference.id.clone());
    let second = save(s, w)?.memory;
    let plain = (MemoryKind::Fact, Origin::Person, None, false);
    expect(fields(&second) == plain, || {
        format!("the revision is {:?}", fields(&second))
    })?;
    let old = wait(s.revisions(&first.reference.id));
    let kinds: Vec<MemoryKind> = old.iter().map(|m| m.kind).collect();
    expect(kinds == [MemoryKind::Preference, MemoryKind::Fact], || {
        format!("the revisions are {kinds:?}")
    })
}

fn pin_and_uses<S: Store>(s: &S) -> Result<(), String> {
    let one = save(s, write(&Place::user(), "Walks to work.", 1))?.memory;
    let two = save(s, write(&Place::user(), "Cycles on Sundays.", 2))?.memory;
    expect(!one.pinned && one.uses == 0, || {
        format!(
            "a new memory is pinned {} with {} uses",
            one.pinned, one.uses
        )
    })?;
    let (a, b) = (one.reference.id.clone(), two.reference.id.clone());
    wait(s.pin(&a, true)).map_err(|e| format!("pin failed: {e}"))?;
    let gone = MemoryId::from("mem_none");
    wait(s.used(&[a.clone(), b.clone(), gone.clone()]));
    wait(s.used(std::slice::from_ref(&a)));
    let mut w = write(&Place::user(), "Walks to work every day.", 3);
    w.replaces = Some(a.clone());
    let revised = save(s, w)?.memory;
    expect(revised.pinned && revised.uses == 2, || {
        format!(
            "after a revision: pinned {} with {} uses",
            revised.pinned, revised.uses
        )
    })?;
    let listed = wait(s.list(&Place::user()));
    let seen: Vec<(bool, u64)> = listed.iter().map(|m| (m.pinned, m.uses)).collect();
    expect(seen == [(true, 2), (false, 1)], || {
        format!("listed as {seen:?}")
    })?;
    wait(s.pin(&a, false)).map_err(|e| format!("unpin failed: {e}"))?;
    let got = wait(s.get(&revised.reference)).ok_or("get gave nothing")?;
    expect(!got.pinned, || "the pin stayed".into())?;
    let missing = wait(s.pin(&gone, true)).err().map(|e| e.code);
    expect(missing == Some(errors::NOT_FOUND), || {
        format!("pinning a memory that is not there: {missing:?}")
    })
}
