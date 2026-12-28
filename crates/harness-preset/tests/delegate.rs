// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The built-in `delegate` preset and the `[delegate]` table (AGT-04,
//! AGT-07).

use harness_core::kits::agents::DELEGATE_PERSONA;
use harness_core::SessionClass;
use harness_preset::*;

fn parsed(text: &str) -> Parsed {
    parse(text)
}

// T-AGT-04-1
#[test]
fn builtin_delegate_preset_is_minimal() {
    let (_, p) = builtin("delegate").expect("a built-in preset named delegate");
    let errors = p
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error);
    let errors: Vec<_> = errors.collect();
    assert!(errors.is_empty(), "{errors:?}");
    let preset = p.preset.unwrap();
    assert_eq!(preset.class, SessionClass::Delegated);
    assert!(!preset.ask.enabled);
    assert!(!preset.display.enabled);
    assert!(!preset.tools.client);
    assert!(!preset.skills.save);
    assert!(!preset.memory.enabled);
    assert_eq!(preset.title, TitleMode::Off);
    let persona = preset
        .prompt
        .first()
        .map(|s| s.text.clone())
        .unwrap_or_default();
    assert_eq!(persona, DELEGATE_PERSONA);
    assert!(persona.ends_with("Do not ask questions."));
    assert!(persona.contains("Only your last reply reaches the other assistant."));
}

// T-AGT-07-1
#[test]
fn delegate_table_defaults_and_ranges() {
    let base = "id = \"x\"\nversion = 1\nname = \"X\"\n[model]\nid = \"local:default\"\n";
    let p = parsed(&format!("{base}[delegate]\n"));
    let d = p.preset.expect("an empty table is valid").delegate;
    assert_eq!(
        (d.share_percent, d.max_children, d.max_per_turn, d.steps),
        (25, 2, 6, 30)
    );
    assert_eq!(d.wall_seconds, None);
    let p = parsed(&format!("{base}[delegate]\nmax_children = 0\n"));
    let at = p.diagnostics.iter().find(|d| d.severity == Severity::Error);
    assert_eq!(at.map(|d| d.path.as_str()), Some("delegate.max_children"));
}
