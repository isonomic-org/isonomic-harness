// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! files-guard: a whole rewrite after a full read. The session reads
//! Design/a.md, whose result tells the version and the lines shown; the
//! next turn replaces it, allowed because the log shows it was read in
//! full at that version.

use super::build::*;
use super::kits_files::*;
use crate::recorder::Recorder;
use harness_core::*;

/// The file the fixture adds to the seed of `kits_files`, as (folder id,
/// path, text).
pub const ADDED: (&str, &str, &str) = ("f1", "a.md", "one\ntwo\n");

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "chat", Profile::Standard);

    open(&mut r, &mut s, "Sum up a.md for me.", true);
    ok_with(
        &mut r,
        &mut s,
        "cal_0001",
        "read_file",
        args([("path", "Design/a.md")]),
        "Design/a.md, lines 1 to 2 of 2.\none\ntwo\n",
        &shown("m1", 1, 2, 2),
    );
    close(&mut r, &mut s, "It has two lines: one and two.");

    open(&mut r, &mut s, "Rewrite it in capitals.", false);
    let diff = "-one\n-two\n+ONE\n+TWO\n";
    ok_with(
        &mut r,
        &mut s,
        "cal_0002",
        "write_file",
        args([("path", "Design/a.md"), ("text", "ONE\nTWO\n")]),
        "Replaced Design/a.md (8 bytes, was 8).",
        &changed("m2", 2, 2, Some([1, 2, 1, 2]), diff),
    );
    close(&mut r, &mut s, "Done: ONE and TWO.");
    r.finish()
}
