// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `cargo xtask replay [fixture] [--write]`: rebuild every model request
//! of every fixture from its log alone, through the JSONL interchange
//! format, and compare each fixture's combined digest with
//! `fixtures/REQUESTS.json`; `--write` rewrites that file. With
//! `--rerun`, run the fixtures again instead (`rerun.rs`).
//!
//! A request that holds memory references is also resolved from the log:
//! a memory deleted anywhere in it is redacted, and any other reference
//! takes the text its write saved. Every redaction must trace to a
//! delete, and every other reference to a write, or the replay fails.

use harness_core::*;
use harness_log::history::{request_for, resolve_fork};
use harness_log::recall::{memory_refs, resolve_memory, RefText, RefTexts};
use harness_log::{decode, ModelRequest};
use std::collections::BTreeMap;
use std::time::Instant;

/// Every session of a log, each resolved (a fork carries its parent's
/// prefix), or why it could not be: a fork whose parent the log lacks is
/// `parent missing: <id>`.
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
    match parent.map(|p| (own.get(&p), p)) {
        Some((Some(p), _)) => resolve_fork(&resolve(own, p)?, evs).map_err(|e| e.to_string()),
        Some((None, id)) => Err(format!("parent missing: {id}")),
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
pub fn memory_texts(events: &[SessionEvent]) -> RefTexts {
    let mut written: BTreeMap<(SessionId, CallId), String> = BTreeMap::new();
    let mut last_result: BTreeMap<SessionId, CallId> = BTreeMap::new();
    let mut texts = RefTexts::new();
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
                    texts.insert(&m.reference, RefText::Text(t.clone()));
                }
            }
            _ => {}
        }
    }
    for (id, t) in texts.iter_mut() {
        if deleted.contains(id) {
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
            if texts.contains(&r) {
                continue;
            }
            if deleted.contains(&r.id) {
                texts.insert(&r, RefText::Deleted);
            } else if !out.untraced.contains(&r) {
                out.untraced.push(r);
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

/// The committed request digests, from the workspace root.
pub const REQUESTS: &str = "fixtures/REQUESTS.json";

/// How one fixture replayed.
#[derive(Debug, Default)]
pub struct Row {
    /// Events in the fixture.
    pub events: usize,
    /// Requests rebuilt.
    pub requests: usize,
    /// Of those, requests that hold a memory reference.
    pub memory: usize,
    /// Of those, requests with a memory redacted.
    pub redacted: usize,
    /// How long the replay took.
    pub ms: f64,
    /// `fnv1a64` of the request digests joined by a line break, in the
    /// order sessions sort and steps appear.
    pub digest: String,
    /// What could not be rebuilt, one line each.
    pub errors: Vec<String>,
}

/// Rebuild every request of a fixture from its JSONL generation.
pub fn replay(f: &harness_testkit::Fixture) -> Row {
    let t0 = Instant::now();
    let mut row = Row::default();
    let generation = match decode(&f.jsonl()) {
        Ok(g) => g,
        Err(e) => {
            row.errors.push(format!("{}: {e:?}", f.name));
            return row;
        }
    };
    let mut digests = Vec::new();
    let mut built = Vec::new();
    for (id, resolved) in sessions(&generation.events) {
        match resolved.and_then(|r| requests(&id, &r)) {
            Ok(rs) => {
                digests.extend(rs.iter().map(|(_, r)| r.digest()));
                built.extend(rs.into_iter().map(|(_, r)| r));
            }
            Err(e) => row.errors.push(format!("{}: {id}: {e}", f.name)),
        }
    }
    let memory = replay_memory(&generation.events, &built);
    for r in &memory.untraced {
        row.errors.push(format!(
            "{}: memory {} revision {} traces to no write or delete",
            f.name, r.id, r.revision
        ));
    }
    row.events = generation.events.len();
    row.requests = digests.len();
    row.memory = memory.requests;
    row.redacted = memory.redacted;
    row.digest = future::fnv1a64(digests.join("\n").as_bytes());
    row.ms = t0.elapsed().as_secs_f64() * 1000.0;
    row
}

/// `fixtures/REQUESTS.json`: `{"fixtures":{"<name>":"<16 hex>"}}`.
pub fn parse_requests(text: &str) -> Result<BTreeMap<String, String>, String> {
    use serde_json::Value as Json;
    let doc: Json = serde_json::from_str(text).map_err(|e| format!("{REQUESTS}: {e}"))?;
    let Some(Json::Object(map)) = doc.get("fixtures") else {
        return Err(format!("{REQUESTS} has no fixtures object"));
    };
    map.iter()
        .map(|(name, d)| match d.as_str() {
            Some(d) => Ok((name.clone(), d.to_owned())),
            None => Err(format!("{REQUESTS}: {name} has no digest")),
        })
        .collect()
}

/// The text of `fixtures/REQUESTS.json` for these rows, in their order.
pub fn requests_text(rows: &[(String, String)]) -> String {
    let lines: Vec<String> = rows
        .iter()
        .map(|(name, d)| format!("    {}: {}", serde_json::json!(name), serde_json::json!(d)))
        .collect();
    format!("{{\n  \"fixtures\": {{\n{}\n  }}\n}}\n", lines.join(",\n"))
}

/// Each row whose digest is not the listed one:
/// `<name>: requests changed (<old> to <new>)`, `none` for an unlisted name.
pub fn changed(list: &BTreeMap<String, String>, rows: &[(String, String)]) -> Vec<String> {
    rows.iter()
        .filter(|(name, d)| list.get(name) != Some(d))
        .map(|(name, d)| {
            let old = list.get(name).map_or("none", String::as_str);
            format!("{name}: requests changed ({old} to {d})")
        })
        .collect()
}

/// `cargo xtask replay [fixture] [--write | --rerun]`: the exit code, 0
/// when every request rebuilds and every digest is the committed one, 1
/// when not, 2 for an unknown fixture or flag. `--write` rewrites the list
/// instead of comparing with it; `--rerun` runs the fixtures again from
/// their logs.
pub fn command(root: &std::path::Path, args: &[String]) -> u8 {
    let all = harness_testkit::fixtures::all();
    let (mut write, mut again) = (false, false);
    let mut only = None;
    for a in args {
        match a.as_str() {
            "--write" if !again => write = true,
            "--rerun" if !write => again = true,
            name if name.starts_with("--") || only.is_some() => {
                eprintln!("usage: cargo xtask replay [fixture] [--write | --rerun]");
                return 2;
            }
            name => only = Some(name.to_owned()),
        }
    }
    if let Some(name) = &only {
        if !all.iter().any(|f| f.name == name) {
            let names: Vec<&str> = all.iter().map(|f| f.name).collect();
            eprintln!("error: no fixture {name}; fixtures: {}", names.join(", "));
            return 2;
        }
    }
    let done = match again {
        true => crate::rerun::run(root, only.as_deref()),
        false => digests(root, &all, only.as_deref(), write),
    };
    match done {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("error: {message}");
            1
        }
    }
}

fn digests(
    root: &std::path::Path,
    all: &[harness_testkit::Fixture],
    only: Option<&str>,
    write: bool,
) -> Result<(), String> {
    let path = root.join(REQUESTS);
    let list = match std::fs::read_to_string(&path) {
        Ok(text) => parse_requests(&text)?,
        Err(_) if write => BTreeMap::new(),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    println!(
        "{:<16} {:>7} {:>9} {:>7} {:>9} {:>10}  digest of every request",
        "fixture", "events", "requests", "memory", "redacted", "ms"
    );
    let mut failed = false;
    let mut rows = Vec::new();
    for f in all.iter().filter(|f| only.is_none_or(|o| o == f.name)) {
        let row = replay(f);
        for e in &row.errors {
            eprintln!("{e}");
            failed = true;
        }
        println!(
            "{:<16} {:>7} {:>9} {:>7} {:>9} {:>10.1}  {}",
            f.name, row.events, row.requests, row.memory, row.redacted, row.ms, row.digest
        );
        rows.push((f.name.to_owned(), row.digest));
    }
    if failed {
        return Err("some requests could not be rebuilt".into());
    }
    let changes = changed(&list, &rows);
    if write {
        let mut out: Vec<(String, String)> = Vec::new();
        for f in all {
            let new = rows.iter().find(|(n, _)| n == f.name).map(|(_, d)| d);
            if let Some(d) = new.or_else(|| list.get(f.name)) {
                out.push((f.name.to_owned(), d.clone()));
            }
        }
        std::fs::write(&path, requests_text(&out)).map_err(|e| e.to_string())?;
        for c in &changes {
            println!("{}", c.split(':').next().unwrap_or_default());
        }
        return Ok(());
    }
    for c in &changes {
        eprintln!("{c}");
    }
    match changes.is_empty() {
        true => Ok(()),
        false => Err(format!(
            "request digests differ from {REQUESTS}; run `cargo xtask replay --write` and say why"
        )),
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
