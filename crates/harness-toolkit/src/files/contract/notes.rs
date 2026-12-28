// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The contract's row for instruction files (MEM-24): they are found and
//! read through the folder's own service, so a link that leads out of the
//! folder places nothing.

use super::*;
use crate::files::notes::{load, MemoryTrust, NotesRules};

// T-MEM-24-2
pub(super) fn instruction_file_linked_out_of_folder_is_refused<B: Bench>(make: &impl Fn() -> B) {
    let b = arranged(make);
    b.symlink("f1", "AGENTS.md", None);
    let rules = NotesRules {
        names: vec!["AGENTS.override.md".into(), "AGENTS.md".into()],
        cap: 600,
        read_offered: true,
    };
    let app = AppId::from("chat");
    let (found, _) = wait(load(&b, &app, &rules, &MemoryTrust::default()));
    for n in found.iter().filter(|n| n.entry.folder == "Design") {
        assert_eq!(n.entry.shown, 0, "a link out of the folder shows nothing");
        assert_eq!(n.text, "", "and no text");
    }
    assert!(!found.iter().any(|n| n.text.contains("TOP SECRET")));
}
