// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A snapshot of every tool spec harness-core defines, so a change to what
//! the model is offered shows up in review. `UPDATE_SNAPSHOTS=1 cargo test
//! -p harness-core --test specs` rewrites it.

use harness_core::ask::user::ask_user_spec;
use harness_core::ask::{ask_tool_spec, ASK_SPECS};
use harness_core::display::{Tier, DISPLAY_SPECS};
use harness_core::kits::agents::AGENTS_SPECS;
use harness_core::kits::memory::MEMORY_SPECS;
use harness_core::kits::speech::SPEECH_SPECS;
use harness_core::kits::{
    KitField, KitSpec, BROWSER_SPECS, COMPUTER_SPECS, CONNECTION_SPECS, DOCUMENTS_SPECS,
    FILES_SPECS, MEDIA_SPECS, RUNTIME_SPECS, WEB_SPECS,
};
use harness_core::offer::bytes::{check_spec, spec_bytes, SPEC_MAX};
use harness_core::shell::SHELL_SPECS;
use harness_core::skills::SKILL_SPECS;
use harness_core::{ToolSpec, Value};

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

/// The runtime and connection specs.
const RUNTIME_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/specs-runtime.json"
);

/// The agents package's specs: `delegate_task`, then `ask_user`.
const AGENTS_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/specs-agents.json"
);

/// `delegate_task` and `ask_user`, as offered.
fn agents_specs() -> Vec<ToolSpec> {
    let mut specs: Vec<ToolSpec> = AGENTS_SPECS.iter().map(|k| k.tool_spec()).collect();
    specs.push(ask_user_spec());
    specs
}

#[test]
fn the_agents_specs_match_their_snapshot() {
    check(AGENTS_PATH, &agents_specs());
}

/// The `media` and `documents` kits' specs, in a snapshot of their own,
/// at their planned sizes.
const KITS2_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/specs-kits2.json"
);

#[test]
fn the_media_and_documents_specs_match_their_snapshot() {
    let all = MEDIA_SPECS.iter().chain(DOCUMENTS_SPECS);
    let specs: Vec<ToolSpec> = all.map(|k| k.tool_spec()).collect();
    let sizes: Vec<usize> = specs.iter().map(spec_bytes).collect();
    assert_eq!(sizes, [305, 295, 400, 397]);
    check(KITS2_PATH, &specs);
}

const MEMORY_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/specs-memory.json"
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
    // So do the web and browser kits: one snapshot would be over the size
    // limit for a file.
    let mut web: Vec<ToolSpec> = WEB_SPECS.iter().map(|k| k.tool_spec()).collect();
    web.extend(BROWSER_SPECS.iter().map(|k| k.tool_spec()));
    check(WEB_PATH, &web);
}

/// The computer kit's nine specs.
const COMPUTER_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/specs-computer.json"
);

#[test]
fn the_computer_specs_match_their_snapshot() {
    let specs: Vec<ToolSpec> = COMPUTER_SPECS.iter().map(|k| k.tool_spec()).collect();
    check(COMPUTER_PATH, &specs);
}

/// The speech kit's two specs.
const SPEECH_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/specs-speech.json"
);

#[test]
fn the_speech_specs_match_their_snapshot() {
    let specs: Vec<ToolSpec> = SPEECH_SPECS.iter().map(|k| k.tool_spec()).collect();
    let sizes: Vec<usize> = specs.iter().map(spec_bytes).collect();
    assert_eq!(sizes, [381, 218]);
    check(SPEECH_PATH, &specs);
}

/// Every kit spec, as offered.
fn kit_specs() -> Vec<(&'static KitSpec, ToolSpec)> {
    FILES_SPECS
        .iter()
        .chain(WEB_SPECS)
        .chain(BROWSER_SPECS)
        .chain(SHELL_SPECS)
        .chain(MEDIA_SPECS)
        .chain(DOCUMENTS_SPECS)
        .chain(COMPUTER_SPECS)
        .chain(SPEECH_SPECS)
        .map(|k| (k, k.tool_spec()))
        .collect()
}

/// Rule 5.2 for one spec's flat fields.
fn fits_field_limits(name: &str, description: &str, fields: &[KitField]) {
    assert!(name.len() <= 24, "{name}");
    assert!(
        name.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
        "{name}"
    );
    assert!(description.chars().count() <= 140, "{name}");
    assert!(!description.contains('\n'), "{name}");
    assert!(fields.len() <= 4, "{name}");
    for f in fields {
        assert!(f.description.chars().count() <= 40, "{name}.{}", f.name);
        let kinds = ["string", "integer", "number", "boolean"];
        assert!(kinds.contains(&f.kind), "{name}.{}", f.name);
    }
}

// T-TLS-01-1
#[test]
fn every_kit_spec_fits_the_field_limits() {
    for (k, spec) in kit_specs() {
        fits_field_limits(k.name, k.description, k.fields);
        let props = spec.input_schema.get("properties").unwrap();
        let Value::Object(props) = props else {
            panic!()
        };
        assert!(props.len() <= 4);
    }
    for p in RUNTIME_SPECS.iter().chain(CONNECTION_SPECS) {
        fits_field_limits(p.name, p.description, p.fields);
    }
}

#[test]
fn every_engine_spec_is_at_most_400_bytes() {
    let mut all: Vec<ToolSpec> = kit_specs().into_iter().map(|(_, s)| s).collect();
    all.extend(SKILL_SPECS.iter().map(|k| k.tool_spec()));
    all.extend(
        RUNTIME_SPECS
            .iter()
            .chain(CONNECTION_SPECS)
            .map(|p| p.tool_spec()),
    );
    all.extend(MEMORY_SPECS.iter().map(|k| k.tool_spec()));
    for s in &all {
        assert_eq!(check_spec(s, SPEC_MAX), Ok(()), "{}", s.name);
    }
}

/// The seven web and browser specs, at the sizes the kits were planned
/// at: 836 bytes for the web kit, 1,154 for the browser kit.
#[test]
fn web_and_browser_specs_have_their_planned_sizes() {
    let sizes: Vec<usize> = WEB_SPECS
        .iter()
        .chain(BROWSER_SPECS)
        .map(|k| spec_bytes(&k.tool_spec()))
        .collect();
    assert_eq!(sizes, [312, 260, 264, 265, 354, 396, 139]);
}

#[test]
fn runtime_specs_match_their_snapshot() {
    let specs: Vec<ToolSpec> = RUNTIME_SPECS
        .iter()
        .chain(CONNECTION_SPECS)
        .map(|p| p.tool_spec())
        .collect();
    let sizes: Vec<usize> = specs.iter().map(spec_bytes).collect();
    assert_eq!(sizes, [320, 310, 295, 373, 399]);
    check(RUNTIME_PATH, &specs);
}

/// The memory kit's four specs in a snapshot of their own, at their
/// planned sizes: 1,153 bytes in all, 683 for the two core tools.
#[test]
fn memory_specs_match_their_snapshot() {
    let specs: Vec<ToolSpec> = MEMORY_SPECS.iter().map(|p| p.tool_spec()).collect();
    let sizes: Vec<usize> = specs.iter().map(spec_bytes).collect();
    assert_eq!(sizes, [396, 287, 270, 200]);
    assert_eq!(sizes.iter().sum::<usize>(), 1_153);
    for p in MEMORY_SPECS {
        fits_field_limits(p.name, p.description, p.fields);
    }
    check(MEMORY_PATH, &specs);
}

/// The sizes snapshot: spec byte counts by kit.
const SIZES_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/sizes.json");
/// The error codes snapshot.
const CODES_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/codes.json");

/// The length of a spec's canonical rendering: its name, its description
/// and its input schema as compact JSON, the count the size check uses.
fn rendered(s: &ToolSpec) -> usize {
    let n =
        s.name.len() + s.description.len() + serde_json::to_string(&s.input_schema).unwrap().len();
    assert_eq!(n, spec_bytes(s), "{}", s.name);
    n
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
    let computer = COMPUTER_SPECS.iter().map(|k| k.tool_spec()).collect();
    kits.push(("computer", computer));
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
    let plain =
        |list: &[harness_core::kits::PlainSpec]| list.iter().map(|p| p.tool_spec()).collect();
    kits.push(("runtime", plain(RUNTIME_SPECS)));
    kits.push(("connectors", plain(CONNECTION_SPECS)));
    kits.push((
        "memory",
        MEMORY_SPECS.iter().map(|k| k.tool_spec()).collect(),
    ));
    kits.push(("agents", agents_specs()));
    for list in [MEDIA_SPECS, DOCUMENTS_SPECS] {
        kits.push((list[0].kit, list.iter().map(|k| k.tool_spec()).collect()));
    }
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
    use harness_core::kits::{connection_errors, files_errors, tool_errors, web_errors};
    use harness_core::{components, policy_codes, runtime, senses, shell};
    let lists: [&[&str]; 19] = [
        policy_codes::ALL,
        files_errors::ALL,
        web_errors::ALL,
        harness_core::kits::browser_errors::ALL,
        shell::errors::ALL,
        components::CODES,
        runtime::errors::ALL,
        senses::errors::ALL,
        tool_errors::ALL,
        connection_errors::ALL,
        harness_core::kits::memory::memory_errors::ALL,
        harness_core::kits::memory::sessions_errors::ALL,
        harness_core::kits::agents::errors::ALL,
        harness_core::kits::media_errors::ALL,
        harness_core::kits::notify_errors::ALL,
        harness_core::kits::documents_errors::ALL,
        harness_core::attach::attach_errors::ALL,
        harness_core::feedback::feedback_errors::ALL,
        harness_core::kits::computer_errors::ALL,
    ];
    let total: usize = lists.iter().map(|l| l.len()).sum();
    assert_eq!(harness_core::all_codes().len(), total, "no code twice");
    assert_eq!(files_errors::ALL.len(), 25);
    assert_eq!(files_errors::ALL[0], files_errors::NOT_LINKED);
    assert_eq!(*files_errors::ALL.last().unwrap(), files_errors::NOT_KEPT);
    assert_eq!(web_errors::ALL.len(), 10);
    assert_eq!(harness_core::kits::browser_errors::ALL.len(), 9);
    assert_eq!(shell::errors::ALL.len(), 9);
    assert_eq!(policy_codes::ALL.len(), 8);
    assert_eq!(runtime::errors::ALL.len(), 17);
    assert_eq!(senses::errors::ALL.len(), 46);
    assert_eq!(tool_errors::ALL.len(), 13);
    assert_eq!(connection_errors::ALL.len(), 6);
    assert_eq!(harness_core::kits::media_errors::ALL.len(), 4);
    assert_eq!(harness_core::kits::documents_errors::ALL.len(), 14);
    assert_eq!(harness_core::feedback::feedback_errors::ALL.len(), 3);
    assert_eq!(harness_core::kits::computer_errors::ALL.len(), 23);
}
