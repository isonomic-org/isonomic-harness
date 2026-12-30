// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

// T-DIC-11-1
#[test]
fn join_puts_spaces_only_between_spaced_scripts() {
    let segments = [" We ship", "on Friday. ", "", "今日は", "晴れです。", "OK"];
    assert_eq!(join(&segments), "We ship on Friday.今日は晴れです。OK");
    assert_eq!(join(&[]), "");
    assert_eq!(join(&["  ", "a"]), "a");
    assert!(unspaced('ก') && unspaced('ん') && !unspaced('a') && !unspaced('한'));
}
