// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second files suite on the memory store (section 9.5 of the files
//! doc): every row runs, none is skipped.

use harness_toolkit::files::contract::{run_v2, ROWS_V2};
use harness_toolkit::files::MemoryFs;

#[test]
fn the_memory_store_passes_the_second_contract() {
    let report = run_v2(MemoryFs::new);
    report.assert_complete(&[]);
    assert_eq!(report.ran, ROWS_V2);
}
