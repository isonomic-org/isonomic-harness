// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fixture change ledger and the re-run skip list.
//!
//! `fixtures/CHANGES.json` explains every committed fixture's bytes: it is
//! `{"entries":[{"fixture","digest","release","reason"}]}`, append-only, and
//! the last entry naming a fixture carries the digest of its file as
//! `fixtures/MANIFEST.json` has it. A change to a fixture's bytes therefore
//! comes with one new entry saying why. `fixtures/RERUN.json` is
//! `{"skip":[{"fixture","reason"}]}`: fixtures the re-run from their own
//! log leaves out, each with its reason.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// One line of the fixture change ledger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The fixture's name, as the manifest has it.
    pub fixture: String,
    /// The `fnv1a64` digest of its file after the change.
    pub digest: String,
    /// The release of the harness the change was made in.
    pub release: String,
    /// Why the bytes changed.
    pub reason: String,
}

/// Parse `fixtures/CHANGES.json`: `{"entries":[{...}]}`.
pub fn parse_ledger(text: &str) -> Result<Vec<Entry>, String> {
    let doc: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let entries = doc["entries"]
        .as_array()
        .ok_or("the ledger has no entries array")?;
    entries
        .iter()
        .enumerate()
        .map(|(n, e)| {
            let field = |name: &str| {
                e[name]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("entry {}: no string field {name}", n + 1))
            };
            Ok(Entry {
                fixture: field("fixture")?,
                digest: field("digest")?,
                release: field("release")?,
                reason: field("reason")?,
            })
        })
        .collect()
}

/// Violations of the ledger against a manifest, sorted by fixture name:
/// `"<name> has no ledger entry"` for a committed fixture no entry names;
/// `"<name> has an entry without a reason"` for an entry with an empty
/// release or reason; `"<name> changed but its last ledger entry has
/// another digest"` when the manifest's digest of a committed fixture is
/// not the one of the last entry naming it. Entries for a name the
/// manifest lacks (a removed fixture) are allowed.
pub fn check_ledger(manifest: &Value, ledger: &[Entry]) -> Vec<String> {
    let mut committed = BTreeMap::new();
    for f in manifest["fixtures"].as_array().into_iter().flatten() {
        if f["committed"] == true {
            let name = f["name"].as_str().unwrap_or_default();
            committed.insert(name, f["fnv1a64"].as_str().unwrap_or_default());
        }
    }
    let mut names: BTreeSet<&str> = committed.keys().copied().collect();
    names.extend(ledger.iter().map(|e| e.fixture.as_str()));
    let mut out = Vec::new();
    for name in names {
        let entries: Vec<&Entry> = ledger.iter().filter(|e| e.fixture == name).collect();
        let Some(last) = entries.last() else {
            out.push(format!("{name} has no ledger entry"));
            continue;
        };
        if entries
            .iter()
            .any(|e| e.release.trim().is_empty() || e.reason.trim().is_empty())
        {
            out.push(format!("{name} has an entry without a reason"));
        }
        if committed.get(name).is_some_and(|d| *d != last.digest) {
            out.push(format!(
                "{name} changed but its last ledger entry has another digest"
            ));
        }
    }
    out
}

/// Violations of `fixtures/RERUN.json` against the fixture names, in list
/// order: `"<name> is listed twice"`, `"<name> is not a fixture"`,
/// `"<name> has no reason"`.
pub fn check_rerun_list(names: &[&str], list: &Value) -> Vec<String> {
    let Some(skip) = list["skip"].as_array() else {
        return vec!["the list has no skip array".to_owned()];
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in skip {
        let name = item["fixture"].as_str().unwrap_or_default();
        if !seen.insert(name) {
            out.push(format!("{name} is listed twice"));
            continue;
        }
        if !names.contains(&name) {
            out.push(format!("{name} is not a fixture"));
        }
        if item["reason"].as_str().is_none_or(|r| r.trim().is_empty()) {
            out.push(format!("{name} has no reason"));
        }
    }
    out
}
