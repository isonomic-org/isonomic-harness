// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tools this build declines to specify: charts beyond the display set,
//! capture and device tools, payments, and display tools with effects.

use harness_core::display::DISPLAY_SPECS;
use harness_core::kits::agents::AGENTS_SPECS;
use harness_core::kits::memory::MEMORY_SPECS;
use harness_core::kits::{
    KitSpec, BROWSER_SPECS, CONNECTION_SPECS, DOCUMENTS_SPECS, FILES_SPECS, MEDIA_SPECS,
    RUNTIME_SPECS, WEB_SPECS,
};
use harness_core::shell::SHELL_SPECS;
use harness_core::skills::SKILL_SPECS;
use harness_core::ToolKind;

/// Every kit spec list of the `kit_spec` chain.
fn kit_lists() -> Vec<&'static [KitSpec]> {
    vec![
        FILES_SPECS,
        WEB_SPECS,
        BROWSER_SPECS,
        SHELL_SPECS,
        MEMORY_SPECS,
        AGENTS_SPECS,
        MEDIA_SPECS,
        DOCUMENTS_SPECS,
    ]
}

/// Every tool name with its field names.
fn names() -> Vec<(&'static str, Vec<&'static str>)> {
    let mut out: Vec<(&str, Vec<&str>)> = Vec::new();
    for list in kit_lists() {
        out.extend(
            list.iter()
                .map(|s| (s.name, s.fields.iter().map(|f| f.name).collect())),
        );
    }
    for s in SKILL_SPECS {
        out.push((s.name, s.fields.iter().map(|f| f.name).collect()));
    }
    for p in RUNTIME_SPECS.iter().chain(CONNECTION_SPECS) {
        out.push((p.name, p.fields.iter().map(|f| f.name).collect()));
    }
    out.extend(DISPLAY_SPECS.iter().map(|d| (d.name, Vec::new())));
    out
}

// T-KIT-14-1
#[test]
fn no_extra_chart_tools_are_specified() {
    let declined = [
        "render_map",
        "render_radar",
        "render_donut",
        "render_treemap",
        "render_chord",
        "render_sankey",
    ];
    for (name, _) in names() {
        assert!(!declined.contains(&name), "{name}");
    }
}

// T-KIT-30-1
#[test]
fn no_capture_or_device_tool_is_specified() {
    for (name, _) in names() {
        for head in ["camera_", "nodes", "device_"] {
            assert!(!name.starts_with(head), "{name}");
        }
    }
}

// T-KIT-33-1
// Words are compared whole, split on `_`: `show_cards` is a display
// widget of cards, not a payment card.
#[test]
fn no_payment_tool_is_specified() {
    let payment = |part: &str| part.starts_with("pay") || part == "card" || part == "cvc";
    for (name, fields) in names() {
        for word in std::iter::once(name).chain(fields) {
            assert!(!word.split('_').any(payment), "{name}: {word}");
        }
    }
}

// T-KIT-36-1
#[test]
fn display_tools_have_no_effects_and_no_window_control() {
    for d in DISPLAY_SPECS {
        let spec = d.tool_spec();
        assert_eq!(spec.kind, ToolKind::Display, "{}", d.name);
        assert!(spec.effects.is_empty(), "{}", d.name);
        assert!(d.name.starts_with("show_"), "{}", d.name);
    }
}
