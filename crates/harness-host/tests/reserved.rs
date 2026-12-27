// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! No client tool may take the name of a tool the engine offers itself.

use harness_core::kits::RESERVED;

#[test]
fn engine_tool_names_are_reserved() {
    let engine = [harness_loop::FIND_WIDGET]
        .into_iter()
        .chain(harness_policy::memory::TOOLS);
    for name in engine {
        assert!(RESERVED.contains(&name), "{name} is not reserved");
    }
}
