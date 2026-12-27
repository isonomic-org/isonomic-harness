// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! tools-contract: a preset with the shell kit, profile standard. One turn
//! runs `make check`, whose result's meta holds `{"exit_code":3}` beside
//! its scope, then the model answers. The meta is for apps and the log: no
//! model request rebuilt from the log holds it.

use super::build::*;
use super::kits_shell::{asked, close, done, meta, open, FOLDER};
use crate::recorder::Recorder;
use harness_core::*;

/// The preset's prompt.
pub const PROMPT: &str = "You help with code in the person's linked folders.";

/// The fixture's events.
pub fn record() -> Vec<SessionEvent> {
    let mut r = Recorder::new();
    let mut s = interactive(&mut r, "chat", "code", Profile::Standard);
    r.preset_prompt(&mut s, PROMPT);
    open(&mut r, &mut s, "Run the checks in Design.", true);
    asked(
        &mut r,
        &mut s,
        "cal_0001",
        "make check",
        ApprovalRule::ExecutesCode,
        None,
        Decision::Allow,
    );
    let facts = [
        ("path", Value::from(FOLDER.1)),
        ("exit_code", Value::from(3u64)),
    ];
    done(
        &mut r,
        &mut s,
        "cal_0001",
        "Exit code 3.\nOutput:\nlint: 2 files need formatting\n",
        meta(facts, &[]),
        2_400,
    );
    close(
        &mut r,
        &mut s,
        "The checks failed: two files need formatting.",
    );
    r.finish()
}
