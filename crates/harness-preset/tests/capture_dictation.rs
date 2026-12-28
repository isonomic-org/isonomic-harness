// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `[capture]` keys of dictation: the target, the delivery, the
//! spoken commands, the clean-up path, the redelivery window and the
//! ceilings of `max_ms`.

use harness_core::capture::SpokenLevel;
use harness_preset::{builtin, parse, CaptureTarget, Delivery, PolishMode, Severity};

const BASE: &str =
    "id = \"p\"\nversion = 1\nclass = \"interactive\"\n[persona]\nprompt = \"Hi.\"\n";

fn errors(text: &str) -> Vec<String> {
    let parsed = parse(text);
    let errors = parsed.diagnostics.iter();
    let errors = errors.filter(|d| d.severity == Severity::Error);
    errors
        .map(|d| format!("{}: {}", d.path, d.message))
        .collect()
}

fn capture(lines: &str) -> String {
    format!("{BASE}[capture]\n{lines}\n")
}

#[test]
fn dictation_keys_have_their_defaults() {
    let c = parse(BASE).preset.unwrap().capture;
    assert_eq!(c.target, CaptureTarget::Stop);
    assert_eq!(c.deliver, Delivery::Insert);
    assert_eq!(c.spoken, SpokenLevel::Layout);
    assert_eq!(c.polish, PolishMode::Rules);
    assert_eq!(c.redeliver_ms, 600_000);
}

#[test]
fn dictation_keys_are_read() {
    let text = capture(
        "target = \"start\"\ndeliver = \"copy\"\nspoken = \"all\"\npolish = \"model\"\nredeliver_ms = 0",
    );
    let c = parse(&text).preset.unwrap().capture;
    assert_eq!(c.target, CaptureTarget::Start);
    assert_eq!(c.deliver, Delivery::Copy);
    assert_eq!(c.spoken, SpokenLevel::All);
    assert_eq!(c.polish, PolishMode::Model);
    assert_eq!(c.redeliver_ms, 0);
    for bad in [
        "target = \"middle\"",
        "deliver = \"mail\"",
        "spoken = \"some\"",
        "polish = \"magic\"",
        "redeliver_ms = 86400001",
        "redeliver_ms = -1",
    ] {
        assert_eq!(errors(&capture(bad)).len(), 1, "{bad}");
    }
}

/// T-DIC-12-3
#[test]
fn max_ms_over_ceiling_is_refused() {
    let text = capture("kinds = [\"dictation\"]\nmax_ms = 3600000");
    let found = errors(&text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("max_ms") && found[0].contains("1200000"),
        "{found:?}"
    );
    let voice = capture("kinds = [\"voice_input\"]\nmax_ms = 120001");
    let found = errors(&voice);
    assert!(found.iter().any(|e| e.contains("120000")), "{found:?}");
    assert!(errors(&capture("kinds = [\"dictation\"]\nmax_ms = 1200000")).is_empty());
}

#[test]
fn builtin_dictation_preset_cleans_up_without_tools() {
    let (_, parsed) = builtin("dictation").expect("the built-in dictation preset");
    let p = parsed.preset.expect("it parses");
    assert_eq!(p.capture.polish, PolishMode::Auto);
    assert!(
        p.tools.allow.is_empty() && !p.tools.client,
        "the clean-up turn has no tools"
    );
    assert!(p.prompt[0].text.contains("<dictation>"));
}
