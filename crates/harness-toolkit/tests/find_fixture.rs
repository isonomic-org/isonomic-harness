// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tools-find fixture against the tools: what `find_tool` answers over
//! the left-out files and shell tools is what the fixture records.

use harness_testkit::fixtures::tools_find::{left_out, HITS};

#[test]
fn the_recorded_find_result_is_what_find_answers() {
    assert_eq!(
        harness_tools::find::search(&left_out(), "write a file"),
        HITS
    );
}
