// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A snapshot of every tool spec harness-core defines, so a change to what
//! the model is offered shows up in review. `UPDATE_SNAPSHOTS=1 cargo test
//! -p harness-core --test specs` rewrites it.

use harness_core::ask::{ask_tool_spec, ASK_SPECS};
use harness_core::display::DISPLAY_SPECS;
use harness_core::kits::{screen_specs, BROWSER_SPECS, FILES_SPECS, WEB_SPECS};
use harness_core::skills::SKILL_SPECS;
use harness_core::ToolSpec;

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/specs.json");
const WEB_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/specs-web.json"
);

/// Compare `specs` with the snapshot at `path`, rewriting it when asked.
fn matches(path: &str, specs: &[ToolSpec]) {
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
fn every_spec_matches_its_snapshot() {
    let mut specs: Vec<ToolSpec> = DISPLAY_SPECS.iter().map(|d| d.tool_spec()).collect();
    specs.extend(FILES_SPECS.iter().map(|k| k.tool_spec()));
    specs.extend(ASK_SPECS.iter().map(ask_tool_spec));
    specs.extend(SKILL_SPECS.iter().map(|k| k.tool_spec()));
    matches(PATH, &specs);
    // The web and browser kits and the kept screen names have their own
    // file: one snapshot would be over the size limit for a file.
    let mut web: Vec<ToolSpec> = WEB_SPECS.iter().map(|k| k.tool_spec()).collect();
    web.extend(BROWSER_SPECS.iter().map(|k| k.tool_spec()));
    web.extend(screen_specs());
    matches(WEB_PATH, &web);
    // The model-facing size of the kit and skill specs together: the
    // full set of 18 is allowed 4.5 KiB, and these 15 already fill it
    // (`docs/status.md`).
    let sized: Vec<ToolSpec> = FILES_SPECS
        .iter()
        .chain(WEB_SPECS)
        .chain(BROWSER_SPECS)
        .map(|k| k.tool_spec())
        .chain(SKILL_SPECS.iter().map(|k| k.tool_spec()))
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
