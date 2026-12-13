// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `[memory]`: off unless a preset turns it on; the tools it offers, all
//! three by default; a name that is not a memory tool is an error.

use harness_preset::parse;

const BASE: &str =
    "id = \"p\"\nversion = 1\nclass = \"interactive\"\n[persona]\nprompt = \"Hi.\"\n";

#[test]
fn memory_is_off_unless_the_preset_turns_it_on() {
    let p = parse(BASE).preset.unwrap();
    assert!(!p.memory.enabled);
    assert!(p.memory.tools.is_empty());
}

#[test]
fn an_enabled_preset_offers_every_memory_tool_unless_it_names_some() {
    let on = parse(&format!("{BASE}[memory]\nenabled = true\n"))
        .preset
        .unwrap();
    assert!(on.memory.enabled);
    assert_eq!(
        on.memory.tools,
        ["memory_search", "memory_write", "memory_forget"]
    );
    let some = format!("{BASE}[memory]\nenabled = true\ntools = [\"memory_search\"]\n");
    let some = parse(&some).preset.unwrap();
    assert_eq!(some.memory.tools, ["memory_search"]);
    let off = format!("{BASE}[memory]\nenabled = false\ntools = [\"memory_write\"]\n");
    assert!(parse(&off).preset.unwrap().memory.tools.is_empty());
}

#[test]
fn a_tool_that_is_not_a_memory_tool_is_an_error() {
    let bad = format!("{BASE}[memory]\nenabled = true\ntools = [\"read_file\"]\n");
    let parsed = parse(&bad);
    assert!(parsed.has_errors());
    assert!(
        parsed
            .diagnostics
            .iter()
            .any(|d| d.path == "memory.tools[0]"),
        "{:?}",
        parsed.diagnostics
    );
    let unknown = format!("{BASE}[memory]\nenabled = true\nsilently = true\n");
    assert!(parse(&unknown).has_errors());
}
