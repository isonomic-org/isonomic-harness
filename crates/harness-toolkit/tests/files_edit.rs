// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! `edit_file`: the ladder, `all`, re-indenting, and what is refused.

mod files_common;

use harness_core::kits::FILES_SPECS;

// T-FIL-37-1
#[test]
fn no_files_tool_has_a_command_field() {
    for spec in FILES_SPECS {
        let tool = harness_core::kits::kit_spec(spec.name)
            .expect("a kit spec")
            .tool_spec();
        let fields = tool.input_schema.get("properties").expect("fields");
        for word in ["command", "mode", "action"] {
            assert!(fields.get(word).is_none(), "{} has {word}", spec.name);
        }
    }
}
