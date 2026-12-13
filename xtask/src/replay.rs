// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `cargo xtask replay [fixture]`: rebuild every model request of every
//! fixture from its log alone, through the JSONL interchange format.
//!
//! A request that holds memory references is also resolved from the log:
//! a memory deleted anywhere in it is redacted, and any other reference
//! takes the text its write saved. Every redaction must trace to a
//! delete, and every other reference to a write, or the replay fails.

use harness_core::*;
use harness_log::history::{request_for, resolve_fork};
use harness_log::recall::{memory_refs, resolve_memory, RefText};
use harness_log::{decode, ModelRequest};
use std::collections::BTreeMap;
use std::time::Instant;

/// Every session of a log, each resolved (a fork carries its parent's
/// prefix), or why it could not be.
pub fn sessions(events: &[SessionEvent]) -> BTreeMap<SessionId, Result<Vec<SessionEvent>, String>> {
    let mut own: BTreeMap<SessionId, Vec<SessionEvent>> = BTreeMap::new();
    for e in events {
        own.entry(e.session.clone()).or_default().push(e.clone());
    }
    let mut resolved = BTreeMap::new();
    for (id, evs) in &own {
        resolved.insert(id.clone(), resolve(&own, evs));
    }
    resolved
}

fn resolve(
    own: &BTreeMap<SessionId, Vec<SessionEvent>>,
    evs: &[SessionEvent],
) -> Result<Vec<SessionEvent>, String> {
    let parent = evs.iter().find_map(|e| match &e.event {
        Event::Forked(f) => Some(f.from.clone()),
        _ => None,
    });
    match parent.and_then(|p| own.get(&p)) {
        Some(p) => resolve_fork(&resolve(own, p)?, evs).map_err(|e| e.to_string()),
        None => Ok(evs.to_vec()),
    }
}

/// Every request of a resolved session, by step.
pub fn requests(
    session: &SessionId,
    resolved: &[SessionEvent],
) -> Result<Vec<(StepId, ModelRequest)>, String> {
    resolved
        .iter()
        .filter(|e| &e.session == session && matches!(e.event, Event::StepStart(_)))
        .filter_map(|e| e.step.clone())
        .map(|s| {
            request_for(resolved, &s)
                .map(|r| (s.clone(), r))
                .map_err(|e| e.to_string())
        })
        .collect()
}

/// What each memory reference in `events` stands for, from the log
/// alone: deleted when a `memory` event deletes its memory, else the text
/// of the write whose result the reference's `memory` event follows.
pub fn memory_texts(events: &[SessionEvent]) -> BTreeMap<MemoryRef, RefText> {
    let mut written: BTreeMap<(SessionId, CallId), String> = BTreeMap::new();
    let mut last_result: BTreeMap<SessionId, CallId> = BTreeMap::new();
    let mut texts = BTreeMap::new();
    let mut deleted = Vec::new();
    for e in events {
        match &e.event {
            Event::ToolCall(c) if c.tool == "memory_write" => {
                if let Some(t) = c.input.get("text").and_then(Value::as_str) {
                    written.insert((e.session.clone(), c.call.clone()), t.to_owned());
                }
            }
            Event::ToolResult(r) => {
                last_result.insert(e.session.clone(), r.call.clone());
            }
            Event::Memory(m) if m.op == MemoryOp::Deleted => deleted.push(m.reference.id.clone()),
            Event::Memory(m) => {
                let call = last_result.get(&e.session).cloned();
                let text = call.and_then(|c| written.get(&(e.session.clone(), c)));
                if let Some(t) = text {
                    texts.insert(m.reference.clone(), RefText::Text(t.clone()));
                }
            }
            _ => {}
        }
    }
    for (r, t) in texts.iter_mut() {
        if deleted.contains(&r.id) {
            *t = RefText::Deleted;
        }
    }
    texts
}

/// How a fixture's requests with memory replayed.
#[derive(Debug, Default)]
pub struct MemoryReplay {
    /// Requests that hold a memory reference.
    pub requests: usize,
    /// Of those, the requests with a memory redacted.
    pub redacted: usize,
    /// References neither a write nor a delete in the log accounts for.
    pub untraced: Vec<MemoryRef>,
}

/// Resolve every reference in `requests` from `events`; see
/// [`memory_texts`].
pub fn replay_memory(events: &[SessionEvent], requests: &[ModelRequest]) -> MemoryReplay {
    let mut texts = memory_texts(events);
    let deleted: Vec<MemoryId> = events
        .iter()
        .filter_map(|e| match &e.event {
            Event::Memory(m) if m.op == MemoryOp::Deleted => Some(m.reference.id.clone()),
            _ => None,
        })
        .collect();
    let mut out = MemoryReplay::default();
    for req in requests {
        let refs = memory_refs(req);
        if refs.is_empty() {
            continue;
        }
        out.requests += 1;
        for r in refs {
            if let std::collections::btree_map::Entry::Vacant(slot) = texts.entry(r.clone()) {
                if deleted.contains(&r.id) {
                    slot.insert(RefText::Deleted);
                } else if !out.untraced.contains(&r) {
                    out.untraced.push(r);
                }
            }
        }
        let mut resolved = req.clone();
        if resolve_memory(&mut resolved, &texts).is_err() {
            continue;
        }
        if !resolved.redacted.is_empty() {
            out.redacted += 1;
            for r in &resolved.redacted {
                if !deleted.contains(&r.id) && !out.untraced.contains(r) {
                    out.untraced.push(r.clone());
                }
            }
        }
    }
    out
}

pub fn run(only: Option<&str>) -> Result<(), String> {
    let all = harness_testkit::fixtures::all();
    let mut failed = false;
    println!(
        "{:<16} {:>7} {:>9} {:>7} {:>9} {:>10}  digest of every request",
        "fixture", "events", "requests", "memory", "redacted", "ms"
    );
    for f in all.iter().filter(|f| only.is_none_or(|o| o == f.name)) {
        let t0 = Instant::now();
        let generation = decode(&f.jsonl()).map_err(|e| format!("{}: {e:?}", f.name))?;
        let mut digests = Vec::new();
        let mut built = Vec::new();
        for (id, resolved) in sessions(&generation.events) {
            match resolved.and_then(|r| requests(&id, &r)) {
                Ok(rs) => {
                    digests.extend(rs.iter().map(|(_, r)| r.digest()));
                    built.extend(rs.into_iter().map(|(_, r)| r));
                }
                Err(e) => {
                    eprintln!("{}: {id}: {e}", f.name);
                    failed = true;
                }
            }
        }
        let memory = replay_memory(&generation.events, &built);
        for r in &memory.untraced {
            eprintln!(
                "{}: memory {} revision {} traces to no write or delete",
                f.name, r.id, r.revision
            );
            failed = true;
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let all_digest = future::fnv1a64(digests.join("\n").as_bytes());
        println!(
            "{:<16} {:>7} {:>9} {:>7} {:>9} {:>10.1}  {all_digest}",
            f.name,
            generation.events.len(),
            digests.len(),
            memory.requests,
            memory.redacted,
            ms
        );
    }
    if failed {
        Err("some requests could not be rebuilt".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(events: &[SessionEvent]) -> Vec<ModelRequest> {
        let mut out = Vec::new();
        for (id, resolved) in sessions(events) {
            let rs = requests(&id, &resolved.unwrap()).unwrap();
            out.extend(rs.into_iter().map(|(_, r)| r));
        }
        out
    }

    #[test]
    fn a_deleted_memory_replays_as_a_redaction_and_a_kept_one_as_its_text() {
        let events = harness_testkit::fixtures::memory().events;
        let m = replay_memory(&events, &built(&events));
        assert_eq!((m.requests, m.redacted), (4, 4));
        assert!(m.untraced.is_empty());
        let events = harness_testkit::fixtures::chat_basic().events;
        let m = replay_memory(&events, &built(&events));
        assert_eq!((m.requests, m.redacted), (1, 0));
        assert!(m.untraced.is_empty());
    }

    #[test]
    fn a_reference_no_write_or_delete_accounts_for_fails() {
        let mut events = harness_testkit::fixtures::memory().events;
        events.retain(|e| !matches!(e.event, Event::Memory(_)));
        let m = replay_memory(&events, &built(&events));
        assert_eq!(
            m.untraced,
            vec![harness_testkit::fixtures::memory::reference()]
        );
    }
}
