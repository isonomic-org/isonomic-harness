// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `[kits] use`: only a kit the engine carries; nothing is loaded by name.

use harness_preset::parse;

const BASE: &str =
    "id = \"p\"\nversion = 1\nclass = \"interactive\"\n[persona]\nprompt = \"Hi.\"\n";

// T-TLS-30-1
#[test]
fn unknown_kit_name_is_refused() {
    for name in ["teleport", "./kits/mine.so", "files2", "Files", ""] {
        let text = format!("{BASE}[kits]\nuse = [\"files\", {name:?}]\n");
        let parsed = parse(&text);
        assert!(parsed.has_errors(), "{name:?}");
        assert!(parsed.preset.is_none(), "{name:?}");
        let d = parsed
            .diagnostics
            .iter()
            .find(|d| d.path == "kits.use[1]")
            .unwrap_or_else(|| panic!("{:?}", parsed.diagnostics));
        assert_eq!(d.message, format!("\"{name}\" is not a tool kit"));
    }
    for kit in harness_core::offer::KITS {
        let text = format!("{BASE}[kits]\nuse = [{kit:?}]\n");
        assert!(!parse(&text).has_errors(), "{kit}");
    }
}
