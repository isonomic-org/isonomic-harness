// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `[context] screen` and the screen watch's capture keys; no key hides
//! an indicator from the person.

use harness_core::capture::CaptureKind;
use harness_core::screen::ScreenMode;
use harness_preset::{parse, Severity, SCREEN_WATCH_MAX_S};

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

// T-LIV-01-1
#[test]
fn context_screen_key_parses_three_values() {
    for (word, mode) in [
        ("off", ScreenMode::Off),
        ("on_ask", ScreenMode::OnAsk),
        ("watch", ScreenMode::Watch),
    ] {
        let text = format!("{BASE}[context]\nscreen = \"{word}\"\n");
        assert_eq!(parse(&text).preset.unwrap().context.screen, mode);
    }
    assert_eq!(parse(BASE).preset.unwrap().context.screen, ScreenMode::Off);
    let always = format!("{BASE}[context]\nscreen = \"always\"\n");
    assert!(parse(&always).preset.is_none());
    assert_eq!(
        errors(&always),
        [r#"context.screen: expected "off", "on_ask" or "watch""#]
    );
}

#[test]
fn the_screen_watch_is_a_capture_kind_with_a_longest_time() {
    let p = parse(BASE).preset.unwrap();
    assert_eq!(p.capture.screen_watch_max, SCREEN_WATCH_MAX_S);
    let text = format!("{BASE}[capture]\nkinds = [\"screen_watch\"]\nscreen_watch_max = 600\n");
    let p = parse(&text).preset.unwrap();
    assert_eq!(p.capture.kinds, [CaptureKind::ScreenWatch]);
    assert_eq!(p.capture.screen_watch_max, 600);
    for bad in [59, 43_201] {
        let text = format!("{BASE}[capture]\nscreen_watch_max = {bad}\n");
        let e = errors(&text);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].starts_with("capture.screen_watch_max: "), "{e:?}");
    }
}

// T-LIV-18-1
#[test]
fn stealth_and_hidden_indicator_keys_are_refused() {
    for (key, value) in [("stealth", "true"), ("indicator", "false")] {
        let text = format!("{BASE}[senses]\n{key} = {value}\n");
        assert!(parse(&text).preset.is_none());
        let e = errors(&text).join("\n");
        assert!(e.contains(&format!("senses.{key}")), "{e}");
    }
}
