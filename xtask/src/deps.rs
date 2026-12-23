// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The no-I/O allow-list.
//!
//! Two checks for every library crate (every workspace member but xtask):
//!
//! 1. Its resolved normal dependencies, transitively, are all on the
//!    allow-list below. harness-core may depend directly on serde only,
//!    and harness-memory and harness-senses on harness-core and
//!    harness-tools only.
//! 2. Its `src/` never names the standard library's file, network, process,
//!    environment or OS modules or the system clock, read as paths and not
//!    as text (`scan`). All I/O goes through traits the engine implements,
//!    and time comes from the `Clock` trait.
//! 3. Its `tests/` never names the network or process modules, so every
//!    test runs on this machine alone (`scan::TEST_FORBIDDEN`).

use crate::scan::{FORBIDDEN_PATHS, TEST_FORBIDDEN};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

/// Outside crates any library crate may reach, directly or transitively.
const ALLOWED: &[&str] = &[
    "serde",
    "serde_core",
    "serde_derive",
    "serde_json",
    "itoa",
    "ryu",
    "zmij",
    "memchr",
    "proc-macro2",
    "quote",
    "syn",
    "unicode-ident",
    // TOML presets (harness-preset): parsing only, no file access.
    "toml",
    "toml_datetime",
    "toml_parser",
    "serde_spanned",
    "winnow",
];

/// Crates with a tighter rule: their only permitted direct dependencies.
const DIRECT_ONLY: &[(&str, &[&str])] = &[
    ("harness-core", &["serde"]),
    // Memory: the store's traits, the hash and the fakes, nothing more.
    ("harness-memory", &["harness-core", "harness-tools"]),
    // Senses: the traits of what the assistant sees and hears, and fakes.
    ("harness-senses", &["harness-core", "harness-tools"]),
];

/// Crates exempt from both checks.
const EXEMPT: &[&str] = &["xtask"];

pub fn run() -> Result<(), String> {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--all-features",
        ])
        .current_dir(crate::workspace_root())
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let meta: Value =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("metadata json: {e}"))?;

    let members: BTreeSet<String> = meta["workspace_members"]
        .as_array()
        .ok_or("no workspace_members")?
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();

    let mut names = BTreeMap::new();
    let mut dirs = BTreeMap::new();
    for pkg in meta["packages"].as_array().ok_or("no packages")? {
        let id = pkg["id"].as_str().unwrap_or_default().to_owned();
        names.insert(
            id.clone(),
            pkg["name"].as_str().unwrap_or_default().to_owned(),
        );
        if let Some(path) = pkg["manifest_path"].as_str() {
            let dir = std::path::Path::new(path).parent().map(|p| p.to_path_buf());
            dirs.insert(id, dir);
        }
    }

    // Normal (non-dev, non-build) edges of the resolved graph.
    let mut edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for node in meta["resolve"]["nodes"]
        .as_array()
        .ok_or("no resolve graph")?
    {
        let id = node["id"].as_str().unwrap_or_default().to_owned();
        let mut out = Vec::new();
        for dep in node["deps"].as_array().into_iter().flatten() {
            let normal = dep["dep_kinds"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|k| k["kind"].is_null());
            if normal {
                out.push(dep["pkg"].as_str().unwrap_or_default().to_owned());
            }
        }
        edges.insert(id, out);
    }

    let member_names: BTreeSet<&str> = members.iter().map(|id| names[id].as_str()).collect();
    let mut problems = Vec::new();
    for id in &members {
        let name = names[id].as_str();
        if EXEMPT.contains(&name) {
            continue;
        }
        // Direct-only rule.
        if let Some((_, only)) = DIRECT_ONLY.iter().find(|(n, _)| *n == name) {
            for dep in edges.get(id).into_iter().flatten() {
                let dep_name = names[dep].as_str();
                if !only.contains(&dep_name) {
                    problems.push(format!("{name} depends directly on {dep_name}"));
                }
            }
        }
        // Transitive allow-list.
        let mut seen = BTreeSet::new();
        let mut stack = vec![id.clone()];
        while let Some(next) = stack.pop() {
            for dep in edges.get(&next).into_iter().flatten() {
                if seen.insert(dep.clone()) {
                    stack.push(dep.clone());
                }
            }
        }
        for dep in &seen {
            let dep_name = names[dep].as_str();
            if !ALLOWED.contains(&dep_name) && !member_names.contains(dep_name) {
                problems.push(format!("{name} reaches {dep_name}, which is not allowed"));
            }
        }
        // Source and test scans.
        if let Some(Some(dir)) = dirs.get(id) {
            let src = rust_files(dir, "src")?;
            problems.extend(crate::scan::files(name, &src, FORBIDDEN_PATHS));
            let tests = rust_files(dir, "tests")?;
            problems.extend(crate::scan::files(name, &tests, TEST_FORBIDDEN));
        }
    }

    if problems.is_empty() {
        let checked = member_names.iter().filter(|n| !EXEMPT.contains(n)).count();
        println!("deps: {checked} library crates pass the no-I/O allow-list");
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

/// Every `.rs` file under `root/folder`, as (path from `root`, text),
/// sorted by path. A missing folder holds none.
fn rust_files(root: &std::path::Path, folder: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let dir = root.join(folder);
    if dir.is_dir() {
        collect(root, &dir, &mut out)?;
    }
    out.sort();
    Ok(out)
}

fn collect(
    root: &std::path::Path,
    dir: &std::path::Path,
    out: &mut Vec<(String, String)>,
) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            collect(root, &path, out)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let rel = path.strip_prefix(root).unwrap_or(&path);
            let rel = rel.to_string_lossy().replace('\\', "/");
            out.push((rel, text));
        }
    }
    Ok(())
}
