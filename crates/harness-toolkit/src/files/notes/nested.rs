// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Nested instruction files (MEM-29): the directories a successful file
//! tool touched, loaded at the next turn, shallowest first.

use harness_core::value::Value;
use harness_core::{Profile, ToolOutcome};

/// The tools whose ok result touches a directory.
const TOUCHING: [&str; 3] = ["read_file", "write_file", "edit_file"];

/// The directories between a folder's top and a file inside it.
pub fn nested_dirs(path_in_folder: &str) -> Vec<String> {
    let parts: Vec<&str> = path_in_folder
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let dirs = parts.len().saturating_sub(1);
    (1..=dirs).map(|n| parts[..n].join("/")).collect()
}

/// Nested files per folder and session: 0 `Intel`, `Low`, none; 2
/// `Standard`; 4 `High`.
pub fn nested_max(profile: Option<&Profile>) -> usize {
    match profile {
        Some(Profile::Standard) => 2,
        Some(Profile::High) => 4,
        _ => 0,
    }
}

/// Of `touched` (folder, directory) pairs, those to load next: not in
/// `loaded`, shallowest first, within [`nested_max`] per folder.
pub fn nested_to_load(
    profile: Option<&Profile>,
    touched: &[(String, String)],
    loaded: &[(String, String)],
) -> Vec<(String, String)> {
    let max = nested_max(profile);
    let mut fresh: Vec<(String, String)> = Vec::new();
    for t in touched {
        if !loaded.contains(t) && !fresh.contains(t) {
            fresh.push(t.clone());
        }
    }
    fresh.sort_by_key(|(_, dir)| dir.matches('/').count());
    let mut out: Vec<(String, String)> = Vec::new();
    for pair in fresh {
        let had = loaded
            .iter()
            .chain(&out)
            .filter(|(f, _)| *f == pair.0)
            .count();
        if had < max {
            out.push(pair);
        }
    }
    out
}

/// The (folder, directory) pairs a successful `read_file`, `write_file`
/// or `edit_file` result touched, from its meta `path`.
pub fn touched(tool: &str, outcome: &ToolOutcome, meta: Option<&Value>) -> Vec<(String, String)> {
    if !TOUCHING.contains(&tool) || *outcome != ToolOutcome::Ok {
        return Vec::new();
    }
    let Some(path) = meta.and_then(|m| m.get("path")).and_then(Value::as_str) else {
        return Vec::new();
    };
    let Some((folder, rest)) = path.split_once('/') else {
        return Vec::new();
    };
    nested_dirs(rest)
        .into_iter()
        .map(|d| (folder.to_owned(), d))
        .collect()
}
