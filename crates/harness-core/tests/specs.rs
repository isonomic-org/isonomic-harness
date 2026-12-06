// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A snapshot of every tool spec harness-core defines, so a change to what
//! the model is offered shows up in review. `UPDATE_SNAPSHOTS=1 cargo test
//! -p harness-core --test specs` rewrites it.

use harness_core::ask::{ask_tool_spec, ASK_SPECS};
use harness_core::display::DISPLAY_SPECS;
use harness_core::kits::FILES_SPECS;
use harness_core::shell::SHELL_SPECS;
use harness_core::skills::SKILL_SPECS;
use harness_core::ToolSpec;

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/specs.json");
/// The shell kit's specs, in a file of their own: one file would pass the
/// size limit for source files.
const SHELL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/specs-shell.json"
);

fn matches_snapshot(path: &str, specs: &[ToolSpec]) {
    let mut now = serde_json::to_string_pretty(specs).unwrap();
    now.push('\n');
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(path, &now).unwrap();
    }
    let saved = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        saved == now,
        "specs changed: rerun with UPDATE_SNAPSHOTS=1 and review the diff"
    );
}

#[test]
fn the_shell_specs_match_their_snapshot() {
    let specs: Vec<ToolSpec> = SHELL_SPECS.iter().map(|k| k.tool_spec()).collect();
    matches_snapshot(SHELL_PATH, &specs);
}

#[test]
fn every_spec_matches_its_snapshot() {
    let mut specs: Vec<ToolSpec> = DISPLAY_SPECS.iter().map(|d| d.tool_spec()).collect();
    specs.extend(FILES_SPECS.iter().map(|k| k.tool_spec()));
    specs.extend(ASK_SPECS.iter().map(ask_tool_spec));
    specs.extend(SKILL_SPECS.iter().map(|k| k.tool_spec()));
    let mut now = serde_json::to_string_pretty(&specs).unwrap();
    now.push('\n');
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(PATH, &now).unwrap();
    }
    let saved = std::fs::read_to_string(PATH).unwrap_or_default();
    assert!(
        saved == now,
        "specs changed: rerun with UPDATE_SNAPSHOTS=1 and review the diff"
    );
    // The model-facing size of the kit and skill specs together: the
    // design allows the full set of 18 at most 4.5 KiB.
    let sized: Vec<ToolSpec> = FILES_SPECS
        .iter()
        .map(|k| k.tool_spec())
        .chain(SKILL_SPECS.iter().map(|k| k.tool_spec()))
        .chain(SHELL_SPECS.iter().map(|k| k.tool_spec()))
        .collect();
    let bytes: usize = sized
        .iter()
        .map(|s| {
            s.name.len()
                + s.description.len()
                + serde_json::to_string(&s.input_schema).unwrap().len()
        })
        .sum();
    assert!(bytes <= 4608, "kit and skill specs are {bytes} bytes");
}
