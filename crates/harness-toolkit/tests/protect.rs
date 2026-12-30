// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Write protection of instruction files (MEM-33).

mod files_common;

use files_common::*;
use harness_core::SessionId;
use harness_toolkit::files::notes::protected;

// T-MEM-33-1
#[test]
fn protected_names_follow_the_preset_list() {
    let names: Vec<String> = ["AGENTS.override.md", "AGENTS.md", "NOTES.md"]
        .map(String::from)
        .to_vec();
    assert!(protected("Design/sub/notes.MD", &names));
    assert!(!protected("Design/sub/notes.txt", &names));
}

// T-MEM-33-2
#[test]
fn move_onto_instruction_file_is_refused() {
    let b = bench();
    b.fs.put("f1", "draft.md", "Draft.\n");
    let session = SessionId::from(b.session.as_str());
    b.kit.protect(&session, &["NOTES.md".to_string()]);
    let got = b.run(
        "move_path",
        r#"{"from":"Design/draft.md","to":"Design/AGENTS.md"}"#,
    );
    assert_eq!(got.code(), "files.protected");
    assert_eq!(b.fs.get("f1", "draft.md").as_deref(), Some("Draft.\n"));
    let got = b.run(
        "move_path",
        r#"{"from":"Design/draft.md","to":"Design/sub/notes.md"}"#,
    );
    assert_eq!(got.code(), "files.protected");
    assert_eq!(b.fs.get("f1", "draft.md").as_deref(), Some("Draft.\n"));
}
