// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A snapshot of every tool spec harness-core defines, so a change to what
//! the model is offered shows up in review. `UPDATE_SNAPSHOTS=1 cargo test
//! -p harness-core --test specs` rewrites it.

use harness_core::ask::{ask_tool_spec, ASK_SPECS};
use harness_core::display::{Tier, DISPLAY_SPECS};
use harness_core::kits::{screen_specs, BROWSER_SPECS, FILES_SPECS, WEB_SPECS};
use harness_core::shell::SHELL_SPECS;
use harness_core::skills::SKILL_SPECS;
use harness_core::ToolSpec;

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/specs.json");
const SKILLS_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/skills.json");
const WEB_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/specs-web.json"
);
/// The widget tier's specs, in a file of their own, for the same reason.
const WIDGETS_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/specs-widgets.json"
);
/// The shell kit's specs, in a file of their own: one file would pass the
/// size limit for source files.
const SHELL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/specs-shell.json"
);

/// What the kit and skill specs of the full set should take, in bytes.
const TARGET: usize = 4608;
/// What they are held at while they are over `TARGET`. Lower it as specs
/// are shortened; drop it once the total is within `TARGET`. It was 6003
/// before `undo_change` (294 bytes) and `search_files`'s `after` (65).
const HELD: usize = 6362;
const _: () = assert!(
    HELD > TARGET,
    "within the target: check against TARGET alone"
);

/// `specs` against the snapshot at `path`, rewriting it when asked.
fn check(path: &str, specs: &[ToolSpec]) {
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
    check(SHELL_PATH, &specs);
}

#[test]
fn every_spec_matches_its_snapshot() {
    let core = |t: Tier| t == Tier::Core;
    let mut specs: Vec<ToolSpec> = (DISPLAY_SPECS.iter().filter(|d| core(d.tier)))
        .map(|d| d.tool_spec())
        .collect();
    specs.extend(FILES_SPECS.iter().map(|k| k.tool_spec()));
    specs.extend(ASK_SPECS.iter().filter(|a| core(a.tier)).map(ask_tool_spec));
    check(PATH, &specs);
    let mut widgets: Vec<ToolSpec> = (DISPLAY_SPECS.iter().filter(|d| !core(d.tier)))
        .map(|d| d.tool_spec())
        .collect();
    widgets.extend(
        ASK_SPECS
            .iter()
            .filter(|a| !core(a.tier))
            .map(ask_tool_spec),
    );
    check(WIDGETS_PATH, &widgets);
    // The skill tools have a snapshot of their own.
    let skills: Vec<ToolSpec> = SKILL_SPECS.iter().map(|k| k.tool_spec()).collect();
    check(SKILLS_PATH, &skills);
    // So do the web and browser kits and the kept screen names: one
    // snapshot would be over the size limit for a file.
    let mut web: Vec<ToolSpec> = WEB_SPECS.iter().map(|k| k.tool_spec()).collect();
    web.extend(BROWSER_SPECS.iter().map(|k| k.tool_spec()));
    web.extend(screen_specs());
    check(WEB_PATH, &web);
    // The model-facing size of the kit and skill specs together. The
    // full set is meant to fit `TARGET`; these 20 are over it, so
    // until they are shortened (`docs/status.md`) the check holds them
    // at `HELD`, the size they have today: no spec may grow.
    let sized: Vec<ToolSpec> = FILES_SPECS
        .iter()
        .chain(WEB_SPECS)
        .chain(BROWSER_SPECS)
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
    assert!(
        bytes <= HELD,
        "kit and skill specs are {bytes} bytes, held at {HELD} (target {TARGET})"
    );
}

/// The sizes snapshot: spec byte counts by kit.
const SIZES_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/sizes.json");
/// The error codes snapshot.
const CODES_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/codes.json");

/// The length of a spec's canonical rendering: its name, its description
/// and its input schema as compact JSON, the count the size check uses.
fn rendered(s: &ToolSpec) -> usize {
    s.name.len() + s.description.len() + serde_json::to_string(&s.input_schema).unwrap().len()
}

/// Every spec harness-core defines, grouped: each kit by its name, then
/// the skill tools, the core display and ask widgets, and the widget tier.
fn groups() -> Vec<(&'static str, Vec<ToolSpec>)> {
    let core = |t: Tier| t == Tier::Core;
    let mut kits: Vec<(&'static str, Vec<ToolSpec>)> = Vec::new();
    let all_kits = FILES_SPECS.iter().chain(SHELL_SPECS).chain(WEB_SPECS);
    for k in all_kits.chain(BROWSER_SPECS) {
        match kits.iter_mut().find(|(name, _)| *name == k.kit) {
            Some((_, specs)) => specs.push(k.tool_spec()),
            None => kits.push((k.kit, vec![k.tool_spec()])),
        }
    }
    kits.push(("computer", screen_specs()));
    kits.push((
        "skills",
        SKILL_SPECS.iter().map(|k| k.tool_spec()).collect(),
    ));
    let display = |keep: bool| -> Vec<ToolSpec> {
        let shows = DISPLAY_SPECS.iter().filter(|d| core(d.tier) == keep);
        shows.map(|d| d.tool_spec()).collect()
    };
    let asks = |keep: bool| -> Vec<ToolSpec> {
        let asks = ASK_SPECS.iter().filter(|a| core(a.tier) == keep);
        asks.map(ask_tool_spec).collect()
    };
    kits.push(("display", display(true)));
    kits.push(("ask", asks(true)));
    let mut widgets = display(false);
    widgets.extend(asks(false));
    kits.push(("widgets", widgets));
    kits
}

/// `text` against the snapshot at `path`, rewriting it when asked.
fn check_text(path: &str, now: &str) {
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(path, now).unwrap();
    }
    let saved = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        saved == now,
        "{path} changed: rerun with UPDATE_SNAPSHOTS=1 and review the diff"
    );
}

#[test]
fn spec_snapshot_holds_byte_counts() {
    use serde_json::{json, Map, Value};
    let mut out = Map::new();
    for (kit, specs) in groups() {
        let rows: Vec<Value> = specs
            .iter()
            .map(|s| json!({"name": s.name, "bytes": rendered(s)}))
            .collect();
        let total: usize = specs.iter().map(rendered).sum();
        out.insert(kit.into(), json!({"specs": rows, "total": total}));
    }
    let mut now = serde_json::to_string_pretty(&Value::Object(out)).unwrap();
    now.push('\n');
    check_text(SIZES_PATH, &now);
    // Read back: each count is its spec's rendering, each total the sum.
    let saved: Value = serde_json::from_str(&now).unwrap();
    for (kit, specs) in groups() {
        let entry = &saved[kit];
        let rows = entry["specs"].as_array().unwrap();
        assert_eq!(rows.len(), specs.len(), "{kit}");
        let mut sum = 0;
        for (row, spec) in rows.iter().zip(&specs) {
            assert_eq!(row["name"], spec.name.as_str());
            let bytes = row["bytes"].as_u64().unwrap() as usize;
            assert_eq!(bytes, rendered(spec), "{kit} {}", spec.name);
            sum += bytes;
        }
        assert_eq!(entry["total"].as_u64().unwrap() as usize, sum, "{kit}");
    }
}

#[test]
fn every_error_code_has_a_snapshot_line() {
    let codes = harness_core::all_codes();
    let mut sorted = codes.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(codes, sorted, "sorted, each once");
    for c in &codes {
        let (area, name) = c.split_once('.').unwrap_or_default();
        let lower = |s: &str, extra: bool| {
            !s.is_empty()
                && s.chars()
                    .all(|ch| ch.is_ascii_lowercase() || extra && ch == '_')
        };
        assert!(lower(area, false) && lower(name, true), "{c}");
    }
    let mut now = serde_json::to_string_pretty(&codes).unwrap();
    now.push('\n');
    check_text(CODES_PATH, &now);
    let saved: Vec<String> = serde_json::from_str(&now).unwrap();
    assert_eq!(saved, codes);
}

#[test]
fn every_errors_module_lists_each_of_its_codes_once() {
    use harness_core::kits::{files_errors, web_errors};
    use harness_core::{components, runtime, senses, shell};
    let lists: [&[&str]; 7] = [
        files_errors::ALL,
        web_errors::ALL,
        harness_core::kits::browser_errors::ALL,
        shell::errors::ALL,
        components::CODES,
        runtime::errors::ALL,
        senses::errors::ALL,
    ];
    let total: usize = lists.iter().map(|l| l.len()).sum();
    assert_eq!(harness_core::all_codes().len(), total, "no code twice");
    assert_eq!(files_errors::ALL.len(), 16);
    assert_eq!(files_errors::ALL[0], files_errors::NOT_LINKED);
    assert_eq!(*files_errors::ALL.last().unwrap(), files_errors::CHANGED);
    assert_eq!(web_errors::ALL.len(), 6);
    assert_eq!(shell::errors::ALL.len(), 4);
    assert_eq!(runtime::errors::ALL.len(), 17);
    assert_eq!(senses::errors::ALL.len(), 19);
}
