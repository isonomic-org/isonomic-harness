// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `cargo xtask replay --rerun [fixture]`: run every fixture again from its
//! own log through the real loop and host, and compare the two logs once
//! times and ids are set aside.
//!
//! `fixtures/RERUN.json` lists the fixtures that cannot be re-run, each
//! with its reason; a listed fixture that re-runs cleanly fails the
//! command, so the list only shrinks.

use harness_host::rerun::{derive, first_difference, normalise, rerun};
use harness_testkit::Fixture;
use std::path::Path;

/// The skip list, from the workspace root.
pub const RERUN: &str = "fixtures/RERUN.json";

/// The skip list as `(fixture, reason)` pairs, after checking it against
/// the fixture names.
pub fn skip_list(text: &str, names: &[&str]) -> Result<Vec<(String, String)>, String> {
    let list: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("{RERUN}: {e}"))?;
    let found = harness_testkit::ledger::check_rerun_list(names, &list);
    if !found.is_empty() {
        return Err(format!("{RERUN}: {}", found.join("; ")));
    }
    let items = list["skip"].as_array().cloned().unwrap_or_default();
    let field = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or_default().to_owned();
    Ok(items
        .iter()
        .map(|i| (field(i, "fixture"), field(i, "reason")))
        .collect())
}

/// Run a fixture again: `Ok` when the produced log is the fixture after
/// normalisation; else why not, or `line <n>` with both lines.
pub fn check(f: &Fixture) -> Result<(), String> {
    let script = derive(&f.events).map_err(|e| e.to_string())?;
    let produced = rerun(script)?;
    match first_difference(&normalise(&f.events), &normalise(&produced)) {
        None => Ok(()),
        // The header is line 1 of the file.
        Some((n, logged, ran)) => Err(format!(
            "line {}\n  fixture: {logged}\n  re-run:  {ran}",
            n + 2
        )),
    }
}

/// The command over every fixture, or the one named.
pub fn run(root: &Path, only: Option<&str>) -> Result<(), String> {
    let all = harness_testkit::fixtures::all();
    let names: Vec<&str> = all.iter().map(|f| f.name).collect();
    let path = root.join(RERUN);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let skip = skip_list(&text, &names)?;
    let mut failed = Vec::new();
    for f in all.iter().filter(|f| only.is_none_or(|o| o == f.name)) {
        let listed = skip.iter().find(|(name, _)| name == f.name);
        match (check(f), listed) {
            (Ok(()), None) => println!("{:<16} re-runs cleanly", f.name),
            (Err(why), None) => {
                eprintln!("{}: {why}", f.name);
                failed.push(f.name);
            }
            (Ok(()), Some(_)) => {
                eprintln!("{} re-runs cleanly; remove it from RERUN.json", f.name);
                failed.push(f.name);
            }
            (Err(_), Some((_, reason))) => println!("{:<16} not re-run: {reason}", f.name),
        }
    }
    match failed.is_empty() {
        true => Ok(()),
        false => Err(format!("re-run failed for {}", failed.join(", "))),
    }
}
