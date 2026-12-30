// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `[capture]` keys of sound: partials, the microphone, echo handling
//! and voice activity thresholds; no key keeps audio.

use harness_core::capture::EchoCancel;
use harness_preset::{parse, Severity};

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
fn sound_keys_have_their_defaults() {
    let c = parse(BASE).preset.unwrap().capture;
    assert!(c.partials && c.avoid_bluetooth_input);
    assert_eq!((c.echo_cancel, c.vad_start, c.vad_end), (None, 50, 35));
}

#[test]
fn sound_keys_are_read() {
    let text = capture(
        "partials = false\navoid_bluetooth_input = false\necho_cancel = \"on\"\nvad_start = 70\nvad_end = 20",
    );
    let c = parse(&text).preset.unwrap().capture;
    assert!(!c.partials && !c.avoid_bluetooth_input);
    assert_eq!(c.echo_cancel, Some(EchoCancel::On));
    assert_eq!((c.vad_start, c.vad_end), (70, 20));
}

#[test]
fn thresholds_and_echo_out_of_range_fail() {
    for (lines, path) in [
        ("vad_start = 9", "capture.vad_start"),
        ("vad_start = 91", "capture.vad_start"),
        ("vad_start = 40\nvad_end = 50", "capture.vad_end"),
        ("vad_end = 5", "capture.vad_end"),
        ("echo_cancel = \"loud\"", "capture.echo_cancel"),
        ("roles = [\"tiny\"]", "capture.roles[0]"),
    ] {
        let text = capture(lines);
        assert!(parse(&text).preset.is_none(), "{lines}");
        let e = errors(&text);
        assert!(e.iter().any(|m| m.starts_with(path)), "{lines}: {e:?}");
    }
}

#[test]
fn no_key_keeps_audio() {
    for key in ["keep_audio = true", "record_to = \"/tmp\""] {
        let text = capture(key);
        assert!(parse(&text).preset.is_none(), "{key}");
        assert!(!errors(&text).is_empty());
    }
}
