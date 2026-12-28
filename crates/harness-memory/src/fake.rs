// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! [`FakeMemoryStore`]: the store and the resolver in memory. Ids count
//! up (`mem_0001`, ...) and each revision's salt is derived from its id
//! and number, so a run gives the same references every time; the
//! engine's store draws each salt at random. The hashes are real SHA-256.

use crate::*;
use harness_core::future::ready;
use harness_core::hash::sha256;
use std::sync::{Mutex, MutexGuard};

struct Revision {
    memory: Memory,
    salt: Vec<u8>,
}

struct Entry {
    id: MemoryId,
    place: Place,
    /// The kept revisions, oldest first; never empty.
    kept: Vec<Revision>,
    pinned: bool,
    uses: u64,
}

impl Entry {
    fn latest(&self) -> &Revision {
        &self.kept[self.kept.len() - 1]
    }

    /// A kept revision as the store gives it: with the memory's pin and
    /// uses.
    fn give(&self, r: &Revision) -> Memory {
        Memory {
            pinned: self.pinned,
            uses: self.uses,
            ..r.memory.clone()
        }
    }

    fn current(&self) -> Memory {
        self.give(self.latest())
    }
}

#[derive(Default)]
struct State {
    /// The memories, oldest first.
    entries: Vec<Entry>,
    made: u64,
}

/// The memory store in memory, for tests and the in-memory host.
#[derive(Default)]
pub struct FakeMemoryStore {
    state: Mutex<State>,
}

impl FakeMemoryStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// How many memories the store holds.
    pub fn len(&self) -> usize {
        self.lock().entries.len()
    }

    /// Whether the store holds no memory.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The salt of revision `revision` of `id`: 16 bytes, the same every run.
fn salt(id: &MemoryId, revision: u32) -> Vec<u8> {
    sha256(format!("salt:{id}:{revision}").as_bytes())[..16].to_vec()
}

fn valid(place: &Place) -> Result<(), MemoryError> {
    let ok = match place.scope {
        MemoryScope::User => place.owner.is_empty() && place.container.is_none(),
        MemoryScope::App => !place.owner.is_empty(),
        MemoryScope::Agent => !place.owner.is_empty() && place.container.is_none(),
        _ => false,
    };
    if ok {
        return Ok(());
    }
    let msg = "A memory is the user's, one app's (in a container or not) or one agent's.";
    Err(MemoryError::new(errors::BAD_PLACE, msg))
}

fn not_found(id: &MemoryId) -> MemoryError {
    MemoryError::new(errors::NOT_FOUND, format!("There is no memory {id}."))
}

fn revision(id: &MemoryId, number: u32, write: &Write) -> Revision {
    let salt = salt(id, number);
    let reference = MemoryRef {
        id: id.clone(),
        revision: number,
        hash: salted_hash(&salt, &write.text),
    };
    let memory = Memory {
        reference,
        place: write.place.clone(),
        text: write.text.clone(),
        kind: write.kind,
        sensitive: write.sensitive,
        origin: write.origin,
        source: write.source.clone(),
        at: write.at,
        pinned: false,
        uses: 0,
    };
    Revision { memory, salt }
}

impl State {
    fn save(&mut self, write: Write) -> Result<Saved, MemoryError> {
        check_text(&write.text)?;
        valid(&write.place)?;
        let target = match &write.replaces {
            Some(id) => {
                let at = self.entries.iter().position(|e| &e.id == id);
                let at = at.ok_or_else(|| not_found(id))?;
                if self.entries[at].place != write.place {
                    let msg = "A revision stays where its memory is.";
                    return Err(MemoryError::new(errors::OTHER_PLACE, msg));
                }
                Some(at)
            }
            None => {
                let text = normalized(&write.text);
                self.entries.iter().position(|e| {
                    e.place == write.place && normalized(&e.latest().memory.text) == text
                })
            }
        };
        if let Some(at) = target {
            let entry = &mut self.entries[at];
            let number = entry.latest().memory.reference.revision + 1;
            entry.kept.push(revision(&entry.id, number, &write));
            let over = entry.kept.len().saturating_sub(REVISIONS_KEPT);
            entry.kept.drain(..over);
            let memory = entry.current();
            return Ok(Saved {
                op: MemoryOp::Revised,
                memory,
            });
        }
        let held = self
            .entries
            .iter()
            .filter(|e| e.place.same_scope(&write.place));
        if held.count() >= MAX_PER_SCOPE {
            let msg = format!("This scope already holds {MAX_PER_SCOPE} memories.");
            return Err(MemoryError::new(errors::SCOPE_FULL, msg));
        }
        self.made += 1;
        let id = MemoryId::new(format!("mem_{:04}", self.made));
        let first = revision(&id, 1, &write);
        let memory = first.memory.clone();
        self.entries.push(Entry {
            id,
            place: write.place,
            kept: vec![first],
            pinned: false,
            uses: 0,
        });
        Ok(Saved {
            op: MemoryOp::Created,
            memory,
        })
    }

    fn kept(&self, reference: &MemoryRef) -> Option<(&Entry, &Revision)> {
        let entry = self.entries.iter().find(|e| e.id == reference.id)?;
        let number = reference.revision;
        let r = entry
            .kept
            .iter()
            .find(|r| r.memory.reference.revision == number)?;
        Some((entry, r))
    }
}

impl MemoryStore for FakeMemoryStore {
    fn save(&self, write: Write) -> BoxFuture<'_, Result<Saved, MemoryError>> {
        ready(self.lock().save(write))
    }

    fn get<'a>(&'a self, reference: &'a MemoryRef) -> BoxFuture<'a, Option<Memory>> {
        let st = self.lock();
        let found = st.kept(reference).map(|(e, r)| e.give(r));
        ready(found.filter(|m| m.reference == *reference))
    }

    fn revisions<'a>(&'a self, id: &'a MemoryId) -> BoxFuture<'a, Vec<Memory>> {
        let st = self.lock();
        let entry = st.entries.iter().find(|e| &e.id == id);
        let all = entry.map(|e| e.kept.iter().map(|r| e.give(r)).collect());
        ready(all.unwrap_or_default())
    }

    fn search<'a>(
        &'a self,
        query: &'a str,
        places: &'a [Place],
        limit: usize,
    ) -> BoxFuture<'a, Vec<Memory>> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return ready(Vec::new());
        }
        let st = self.lock();
        let mut found: Vec<(usize, Memory)> = st
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| places.iter().any(|p| p.holds(&e.place)))
            .map(|(i, e)| (i, e.current()))
            .filter(|(_, m)| {
                let text = m.text.to_lowercase();
                words.iter().all(|w| text.contains(w.as_str()))
            })
            .collect();
        // The most recent revision first; of two at once, the newer memory.
        found.sort_by(|(i, a), (j, b)| b.at.cmp(&a.at).then(j.cmp(i)));
        ready(found.into_iter().take(limit).map(|(_, m)| m).collect())
    }

    fn list<'a>(&'a self, place: &'a Place) -> BoxFuture<'a, Vec<Memory>> {
        let st = self.lock();
        let held = st.entries.iter().filter(|e| place.holds(&e.place));
        ready(held.map(Entry::current).collect())
    }

    fn delete<'a>(&'a self, id: &'a MemoryId) -> BoxFuture<'a, Result<MemoryRef, MemoryError>> {
        let mut st = self.lock();
        let Some(at) = st.entries.iter().position(|e| &e.id == id) else {
            return ready(Err(not_found(id)));
        };
        // Every revision goes, and its salt with it.
        let entry = st.entries.remove(at);
        ready(Ok(entry.latest().memory.reference.clone()))
    }

    fn pin<'a>(&'a self, id: &'a MemoryId, pinned: bool) -> BoxFuture<'a, Result<(), MemoryError>> {
        let mut st = self.lock();
        ready(match st.entries.iter_mut().find(|e| &e.id == id) {
            Some(e) => {
                e.pinned = pinned;
                Ok(())
            }
            None => Err(not_found(id)),
        })
    }

    fn used<'a>(&'a self, ids: &'a [MemoryId]) -> BoxFuture<'a, ()> {
        let mut st = self.lock();
        for e in st.entries.iter_mut().filter(|e| ids.contains(&e.id)) {
            e.uses += 1;
        }
        ready(())
    }
}

impl MemoryResolver for FakeMemoryStore {
    fn resolve<'a>(
        &'a self,
        reference: &'a MemoryRef,
    ) -> BoxFuture<'a, Result<Resolved, MemoryError>> {
        let st = self.lock();
        ready(match st.kept(reference) {
            Some((_, r)) => checked(reference, &r.salt, &r.memory.text, r.memory.at),
            None => Ok(Resolved::Deleted),
        })
    }
}
