// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Per-call deadlines.

use harness_core::kits::{CONNECTION_SPECS, FILES_SPECS};
use harness_tools::deadline::*;

// T-TLS-11-1
#[test]
fn deadline_defaults_and_clamp() {
    let read = FILES_SPECS[1].tool_spec();
    assert_eq!(deadline_for(&read, None), Some(30_000));
    assert_eq!(deadline_for(&read, Some(0)), Some(30_000));
    let conn = CONNECTION_SPECS[1].tool_spec();
    let engine = |ms: u64| deadline_for(&conn, Some(clamp_connection(ms)));
    assert_eq!(engine(5), Some(1_000));
    assert_eq!(engine(45_000), Some(45_000));
    assert_eq!(engine(900_000), Some(600_000));
    assert_eq!(deadline_for(&conn, None), Some(60_000));
    let write = FILES_SPECS[3].tool_spec();
    assert_eq!(deadline_for(&write, None), None);
    assert_eq!(
        timeout_text(&read, 30_000),
        "read_file did not finish in 30 s and was stopped. Nothing was changed."
    );
}
